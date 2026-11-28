use crate::{now, Library};
use rusqlite::params;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Playlist {
    pub id: i64,
    pub name: String,
    pub parent_id: Option<i64>,
    pub position: i64,
    pub track_count: i64,
    pub duration: f64,
}

fn check_name(name: &str) -> anyhow::Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 120 {
        anyhow::bail!("invalid playlist name");
    }
    Ok(n.to_string())
}

impl Library {
    pub fn create_playlist(&self, name: &str, parent_id: Option<i64>) -> anyhow::Result<i64> {
        let n = check_name(name)?;
        let pos: i64 = self.conn.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM playlists", [], |r| r.get(0))?;
        self.conn.execute(
            "INSERT INTO playlists(name, parent_id, position, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![n, parent_id, pos, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> anyhow::Result<()> {
        let n = check_name(name)?;
        if self.conn.execute("UPDATE playlists SET name = ?2 WHERE id = ?1", params![id, n])? == 0 {
            anyhow::bail!("playlist not found");
        }
        Ok(())
    }

    /// Deletes the playlist (tracks stay in the library).
    pub fn delete_playlist(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn playlists(&self) -> anyhow::Result<Vec<Playlist>> {
        let mut st = self.conn.prepare(
            "SELECT p.id, p.name, p.parent_id, p.position, COUNT(pt.id), COALESCE(SUM(t.duration), 0)
             FROM playlists p LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id LEFT JOIN tracks t ON t.id = pt.track_id
             GROUP BY p.id ORDER BY p.position, p.id",
        )?;
        let v = st
            .query_map([], |r| {
                Ok(Playlist { id: r.get(0)?, name: r.get(1)?, parent_id: r.get(2)?, position: r.get(3)?, track_count: r.get(4)?, duration: r.get(5)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    /// Appends tracks (duplicates allowed, as in DJ set lists).
    pub fn add_to_playlist(&mut self, playlist_id: i64, track_ids: &[i64]) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        let exists: i64 = tx.query_row("SELECT COUNT(*) FROM playlists WHERE id = ?1", [playlist_id], |r| r.get(0))?;
        if exists == 0 {
            anyhow::bail!("playlist not found");
        }
        let mut pos: i64 = tx.query_row("SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?1", [playlist_id], |r| r.get(0))?;
        let mut n = 0;
        for id in track_ids {
            n += tx.execute(
                "INSERT INTO playlist_tracks(playlist_id, track_id, position) SELECT ?1, id, ?3 FROM tracks WHERE id = ?2",
                params![playlist_id, id, pos],
            )?;
            pos += 1;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Removes playlist entries by entry id (`TrackRow::entry_id`).
    pub fn remove_from_playlist(&mut self, playlist_id: i64, entry_ids: &[i64]) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        for e in entry_ids {
            tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND id = ?2", params![playlist_id, e])?;
        }
        Self::compact_positions(&tx, playlist_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Sets a new order: `entry_ids` lists all entries in the desired order.
    pub fn reorder_playlist(&mut self, playlist_id: i64, entry_ids: &[i64]) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        for (i, e) in entry_ids.iter().enumerate() {
            tx.execute("UPDATE playlist_tracks SET position = ?3 WHERE playlist_id = ?1 AND id = ?2", params![playlist_id, e, -(i as i64) - 1])?;
        }
        tx.execute("UPDATE playlist_tracks SET position = -position - 1 WHERE playlist_id = ?1 AND position < 0", [playlist_id])?;
        Self::compact_positions(&tx, playlist_id)?;
        tx.commit()?;
        Ok(())
    }

    fn compact_positions(tx: &rusqlite::Transaction, playlist_id: i64) -> anyhow::Result<()> {
        let ids: Vec<i64> = {
            let mut st = tx.prepare("SELECT id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position, id")?;
            let v = st.query_map([playlist_id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        for (i, id) in ids.iter().enumerate() {
            tx.execute("UPDATE playlist_tracks SET position = ?2 WHERE id = ?1", params![id, i as i64])?;
        }
        Ok(())
    }
}
