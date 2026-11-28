use crate::Library;
use rusqlite::params;
use serde::{Deserialize, Serialize};

pub const MAX_SLOTS: i64 = 16;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HotCue {
    pub slot: i64,
    pub position: f64,
    pub color: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedLoop {
    pub slot: i64,
    pub start: f64,
    pub end: f64,
    pub name: String,
    pub color: String,
}

fn valid_color(c: &str) -> bool {
    c.is_empty() || (c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit()))
}

impl Library {
    pub fn cue_point(&self, track_id: i64) -> anyhow::Result<f64> {
        Ok(self.conn.query_row("SELECT cue_point FROM tracks WHERE id = ?1", [track_id], |r| r.get(0))?)
    }

    pub fn set_cue_point(&self, track_id: i64, pos: f64) -> anyhow::Result<()> {
        if !pos.is_finite() || pos < 0.0 {
            anyhow::bail!("invalid cue point");
        }
        self.conn.execute("UPDATE tracks SET cue_point = ?2 WHERE id = ?1", params![track_id, pos])?;
        Ok(())
    }

    pub fn hot_cues(&self, track_id: i64) -> anyhow::Result<Vec<HotCue>> {
        let mut st = self.conn.prepare("SELECT slot, position, color, name FROM hot_cues WHERE track_id = ?1 ORDER BY slot")?;
        let v = st
            .query_map([track_id], |r| Ok(HotCue { slot: r.get(0)?, position: r.get(1)?, color: r.get(2)?, name: r.get(3)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn set_hot_cue(&self, track_id: i64, cue: &HotCue) -> anyhow::Result<()> {
        if !(0..MAX_SLOTS).contains(&cue.slot) || !cue.position.is_finite() || cue.position < 0.0 || !valid_color(&cue.color) || cue.name.len() > 64 {
            anyhow::bail!("invalid hot cue");
        }
        self.conn.execute(
            "INSERT INTO hot_cues(track_id, slot, position, color, name) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(track_id, slot) DO UPDATE SET position = excluded.position, color = excluded.color, name = excluded.name",
            params![track_id, cue.slot, cue.position, cue.color, cue.name],
        )?;
        Ok(())
    }

    pub fn delete_hot_cue(&self, track_id: i64, slot: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM hot_cues WHERE track_id = ?1 AND slot = ?2", params![track_id, slot])?;
        Ok(())
    }

    pub fn loops(&self, track_id: i64) -> anyhow::Result<Vec<SavedLoop>> {
        let mut st = self.conn.prepare("SELECT slot, start, end, name, color FROM loops WHERE track_id = ?1 ORDER BY slot")?;
        let v = st
            .query_map([track_id], |r| Ok(SavedLoop { slot: r.get(0)?, start: r.get(1)?, end: r.get(2)?, name: r.get(3)?, color: r.get(4)? }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn set_loop(&self, track_id: i64, l: &SavedLoop) -> anyhow::Result<()> {
        if !(0..MAX_SLOTS).contains(&l.slot) || !(l.end > l.start) || l.start < 0.0 || !valid_color(&l.color) || l.name.len() > 64 {
            anyhow::bail!("invalid loop");
        }
        self.conn.execute(
            "INSERT INTO loops(track_id, slot, start, end, name, color) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(track_id, slot) DO UPDATE SET start = excluded.start, end = excluded.end, name = excluded.name, color = excluded.color",
            params![track_id, l.slot, l.start, l.end, l.name, l.color],
        )?;
        Ok(())
    }

    pub fn delete_loop(&self, track_id: i64, slot: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM loops WHERE track_id = ?1 AND slot = ?2", params![track_id, slot])?;
        Ok(())
    }
}
