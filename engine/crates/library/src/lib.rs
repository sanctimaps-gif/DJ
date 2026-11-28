//! NEXUS DJ — music library.
//!
//! SQLite (bundled) database storing tracks, artists, albums, analysis
//! (detected **and** user-corrected values), hot cues, loops, playlists,
//! history, settings, audio devices and MIDI profiles.
//!
//! Audio files are never copied, moved or deleted: the library only stores
//! references (absolute path + volume-relative path + content fingerprint).

pub mod schema;
pub mod volumes;
mod cues;
mod playlists;
mod query;
mod scan;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use cues::{HotCue, SavedLoop};
pub use playlists::Playlist;
pub use query::{SortSpec, Source, TrackQuery, TrackRow};
pub use scan::{CopyMode, ScanProgress, ScanReport};
pub use volumes::VolumeInfo;

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub struct Library {
    pub(crate) conn: Connection,
    db_path: PathBuf,
    cache_dir: PathBuf,
    /// Last known mounted volumes (key -> mount point).
    pub(crate) mounted: std::collections::HashMap<String, VolumeInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AnalysisData {
    pub bpm: f64,
    pub bpm_confidence: f32,
    pub first_beat: f64,
    pub camelot: String,
    pub key_confidence: f32,
    pub loudness_db: f32,
    pub peak: f32,
    pub transients: Vec<f32>,
    pub duration: f64,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct AnalysisRecord {
    pub version: i64,
    pub bpm_detected: Option<f64>,
    pub bpm_corrected: Option<f64>,
    pub bpm_confidence: Option<f64>,
    pub first_beat: Option<f64>,
    pub grid_corrected: Option<f64>,
    pub key_detected: String,
    pub key_corrected: Option<String>,
    pub key_confidence: Option<f64>,
    pub loudness_db: Option<f64>,
    pub peak: Option<f64>,
    pub transients: Vec<f32>,
    pub analyzed_at: i64,
}

impl AnalysisRecord {
    pub fn effective_bpm(&self) -> Option<f64> {
        self.bpm_corrected.or(self.bpm_detected)
    }
    pub fn effective_first_beat(&self) -> Option<f64> {
        self.grid_corrected.or(self.first_beat)
    }
    pub fn effective_key(&self) -> String {
        self.key_corrected.clone().unwrap_or_else(|| self.key_detected.clone())
    }
}

pub const ANALYSIS_VERSION: i64 = 1;

#[derive(Clone, Debug, Serialize)]
pub struct MidiProfile {
    pub id: i64,
    pub name: String,
    pub device_match: String,
    pub mapping: serde_json::Value,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct LibraryStats {
    pub tracks: i64,
    pub missing: i64,
    pub analyzed: i64,
    pub playlists: i64,
    pub artists: i64,
    pub albums: i64,
}

impl Library {
    /// Opens (or creates) the database and runs migrations.
    pub fn open(db_path: &Path, cache_dir: &Path) -> anyhow::Result<Self> {
        if let Some(p) = db_path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::create_dir_all(cache_dir.join("waveforms"))?;
        std::fs::create_dir_all(cache_dir.join("artwork"))?;
        let mut conn = Connection::open(db_path)?;
        Self::configure(&conn)?;
        schema::migrate(&mut conn)?;
        Ok(Self { conn, db_path: db_path.to_path_buf(), cache_dir: cache_dir.to_path_buf(), mounted: Default::default() })
    }

    /// In-memory library (tests).
    pub fn open_in_memory(cache_dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(cache_dir.join("waveforms"))?;
        std::fs::create_dir_all(cache_dir.join("artwork"))?;
        let mut conn = Connection::open_in_memory()?;
        Self::configure(&conn)?;
        schema::migrate(&mut conn)?;
        Ok(Self { conn, db_path: PathBuf::from(":memory:"), cache_dir: cache_dir.to_path_buf(), mounted: Default::default() })
    }

    fn configure(conn: &Connection) -> rusqlite::Result<()> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;",
        )
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn schema_version(&self) -> i64 {
        schema::version(&self.conn).unwrap_or(0)
    }

    // ------------------------------------------------------------------ settings
    pub fn get_setting(&self, key: &str) -> anyhow::Result<Option<serde_json::Value>> {
        let v: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional()?;
        Ok(v.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> anyhow::Result<()> {
        if key.is_empty() || key.len() > 128 {
            anyhow::bail!("invalid setting key");
        }
        self.conn.execute(
            "INSERT INTO settings(key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn all_settings(&self) -> anyhow::Result<serde_json::Map<String, serde_json::Value>> {
        let mut st = self.conn.prepare("SELECT key, value FROM settings")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut m = serde_json::Map::new();
        for r in rows {
            let (k, v) = r?;
            if let Ok(j) = serde_json::from_str(&v) {
                m.insert(k, j);
            }
        }
        Ok(m)
    }

    // ------------------------------------------------------------------ analysis
    pub fn save_analysis(&mut self, track_id: i64, a: &AnalysisData) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        let transients: Vec<u8> = a.transients.iter().flat_map(|t| t.to_le_bytes()).collect();
        tx.execute(
            "INSERT INTO analysis(track_id, version, bpm_detected, bpm_confidence, first_beat, key_detected, key_confidence,
                                  loudness_db, peak, transients, analyzed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(track_id) DO UPDATE SET
                version = excluded.version, bpm_detected = excluded.bpm_detected, bpm_confidence = excluded.bpm_confidence,
                first_beat = excluded.first_beat, key_detected = excluded.key_detected, key_confidence = excluded.key_confidence,
                loudness_db = excluded.loudness_db, peak = excluded.peak, transients = excluded.transients,
                analyzed_at = excluded.analyzed_at",
            params![
                track_id,
                ANALYSIS_VERSION,
                if a.bpm > 0.0 { Some(a.bpm) } else { None },
                a.bpm_confidence as f64,
                a.first_beat,
                a.camelot,
                a.key_confidence as f64,
                a.loudness_db as f64,
                a.peak as f64,
                transients,
                now()
            ],
        )?;
        if a.duration > 0.0 {
            tx.execute("UPDATE tracks SET duration = ?2 WHERE id = ?1", params![track_id, a.duration])?;
        }
        tx.execute("UPDATE tracks SET analyzed = 1 WHERE id = ?1", [track_id])?;
        Self::refresh_effective(&tx, track_id)?;
        tx.commit()?;
        Ok(())
    }

    /// Recomputes the denormalized effective BPM / key columns of `tracks`.
    fn refresh_effective(conn: &Connection, track_id: i64) -> anyhow::Result<()> {
        let rec: Option<(Option<f64>, Option<f64>, String, Option<String>)> = conn
            .query_row(
                "SELECT bpm_detected, bpm_corrected, key_detected, key_corrected FROM analysis WHERE track_id = ?1",
                [track_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((bd, bc, kd, kc)) = rec else { return Ok(()) };
        let bpm = bc.or(bd);
        let cam = kc.unwrap_or(kd);
        let key = nexus_analysis::Key::parse(&cam);
        conn.execute(
            "UPDATE tracks SET bpm = ?2, camelot = ?3, key_name = ?4, key_order = ?5 WHERE id = ?1",
            params![
                track_id,
                bpm,
                key.map(|k| k.camelot()).unwrap_or_default(),
                key.map(|k| k.short()).unwrap_or_default(),
                key.map(|k| k.tonic as i64 * 2 + if k.mode == nexus_analysis::Mode::Minor { 1 } else { 0 })
            ],
        )?;
        Ok(())
    }

    fn ensure_analysis_row(&self, track_id: i64) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO analysis(track_id, version, analyzed_at) VALUES (?1, 0, ?2)",
            params![track_id, now()],
        )?;
        Ok(())
    }

    /// Manual BPM correction (None = revert to detected value).
    pub fn set_bpm(&mut self, track_id: i64, bpm: Option<f64>) -> anyhow::Result<()> {
        if let Some(b) = bpm {
            if !(20.0..=400.0).contains(&b) {
                anyhow::bail!("BPM out of range");
            }
        }
        self.ensure_analysis_row(track_id)?;
        self.conn.execute("UPDATE analysis SET bpm_corrected = ?2 WHERE track_id = ?1", params![track_id, bpm])?;
        Self::refresh_effective(&self.conn, track_id)
    }

    /// Manual key correction (accepts "Am", "8A", "A minor"…; None reverts).
    pub fn set_key(&mut self, track_id: i64, key: Option<&str>) -> anyhow::Result<()> {
        let cam = match key {
            Some(k) => Some(nexus_analysis::Key::parse(k).ok_or_else(|| anyhow::anyhow!("unknown key: {k}"))?.camelot()),
            None => None,
        };
        self.ensure_analysis_row(track_id)?;
        self.conn.execute("UPDATE analysis SET key_corrected = ?2 WHERE track_id = ?1", params![track_id, cam])?;
        Self::refresh_effective(&self.conn, track_id)
    }

    /// Manual beat-grid anchor correction (seconds, None reverts).
    pub fn set_grid(&mut self, track_id: i64, first_beat: Option<f64>) -> anyhow::Result<()> {
        self.ensure_analysis_row(track_id)?;
        self.conn.execute("UPDATE analysis SET grid_corrected = ?2 WHERE track_id = ?1", params![track_id, first_beat])?;
        Ok(())
    }

    pub fn get_analysis(&self, track_id: i64) -> anyhow::Result<Option<AnalysisRecord>> {
        Ok(self
            .conn
            .query_row(
                "SELECT version, bpm_detected, bpm_corrected, bpm_confidence, first_beat, grid_corrected, key_detected,
                        key_corrected, key_confidence, loudness_db, peak, transients, analyzed_at
                 FROM analysis WHERE track_id = ?1",
                [track_id],
                |r| {
                    let blob: Option<Vec<u8>> = r.get(11)?;
                    let transients = blob
                        .unwrap_or_default()
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                        .collect();
                    Ok(AnalysisRecord {
                        version: r.get(0)?,
                        bpm_detected: r.get(1)?,
                        bpm_corrected: r.get(2)?,
                        bpm_confidence: r.get(3)?,
                        first_beat: r.get(4)?,
                        grid_corrected: r.get(5)?,
                        key_detected: r.get(6)?,
                        key_corrected: r.get(7)?,
                        key_confidence: r.get(8)?,
                        loudness_db: r.get(9)?,
                        peak: r.get(10)?,
                        transients,
                        analyzed_at: r.get(12)?,
                    })
                },
            )
            .optional()?)
    }

    /// Track ids that still need (re-)analysis.
    pub fn pending_analysis(&self, limit: usize) -> anyhow::Result<Vec<i64>> {
        let mut st = self.conn.prepare(
            "SELECT t.id FROM tracks t LEFT JOIN analysis a ON a.track_id = t.id
             WHERE t.available = 1 AND (t.analyzed = 0 OR a.version IS NULL OR a.version < ?1)
             ORDER BY t.added_at DESC LIMIT ?2",
        )?;
        let ids = st.query_map(params![ANALYSIS_VERSION, limit as i64], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
        Ok(ids)
    }

    // ------------------------------------------------------------------ waveform cache
    pub fn waveform_cache_path(&self, track_id: i64) -> anyhow::Result<PathBuf> {
        let hash: String = self.conn.query_row("SELECT content_hash FROM tracks WHERE id = ?1", [track_id], |r| r.get(0))?;
        let name = if hash.is_empty() { format!("track-{track_id}") } else { hash };
        Ok(self.cache_dir.join("waveforms").join(format!("{name}.nxwf")))
    }

    pub fn artwork_path(&self, hash: &str) -> Option<PathBuf> {
        if hash.is_empty() || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let dir = self.cache_dir.join("artwork");
        ["jpg", "png", "webp", "gif", "bmp"].iter().map(|e| dir.join(format!("{hash}.{e}"))).find(|p| p.exists())
    }

    pub fn clear_cache(&self) -> anyhow::Result<u64> {
        let mut freed = 0;
        for e in std::fs::read_dir(self.cache_dir.join("waveforms"))?.flatten() {
            freed += e.metadata().map(|m| m.len()).unwrap_or(0);
            let _ = std::fs::remove_file(e.path());
        }
        Ok(freed)
    }

    // ------------------------------------------------------------------ track misc
    pub fn track_path(&self, track_id: i64) -> anyhow::Result<PathBuf> {
        let p: String = self.conn.query_row("SELECT path FROM tracks WHERE id = ?1", [track_id], |r| r.get(0))?;
        Ok(PathBuf::from(p))
    }

    pub fn set_favorite(&self, ids: &[i64], fav: bool) -> anyhow::Result<()> {
        for id in ids {
            self.conn.execute("UPDATE tracks SET favorite = ?2 WHERE id = ?1", params![id, fav as i64])?;
        }
        Ok(())
    }

    pub fn set_rating(&self, id: i64, rating: i64) -> anyhow::Result<()> {
        self.conn.execute("UPDATE tracks SET rating = ?2 WHERE id = ?1", params![id, rating.clamp(0, 5)])?;
        Ok(())
    }

    /// Edits text metadata in the database only (files are not rewritten).
    pub fn update_track_info(&mut self, id: i64, title: Option<&str>, artist: Option<&str>, album: Option<&str>, genre: Option<&str>, comment: Option<&str>) -> anyhow::Result<()> {
        let tx = self.conn.transaction()?;
        if let Some(t) = title {
            tx.execute("UPDATE tracks SET title = ?2 WHERE id = ?1", params![id, t])?;
        }
        if let Some(a) = artist {
            let aid = scan::upsert_artist(&tx, a)?;
            tx.execute("UPDATE tracks SET artist_id = ?2 WHERE id = ?1", params![id, aid])?;
        }
        if let Some(al) = album {
            let aid: Option<i64> = tx.query_row("SELECT artist_id FROM tracks WHERE id = ?1", [id], |r| r.get(0))?;
            let alb = scan::upsert_album(&tx, al, aid)?;
            tx.execute("UPDATE tracks SET album_id = ?2 WHERE id = ?1", params![id, alb])?;
        }
        if let Some(g) = genre {
            tx.execute("UPDATE tracks SET genre = ?2 WHERE id = ?1", params![id, g])?;
        }
        if let Some(c) = comment {
            tx.execute("UPDATE tracks SET comment = ?2 WHERE id = ?1", params![id, c])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Removes tracks from the library (the audio files are NOT deleted).
    pub fn remove_tracks(&mut self, ids: &[i64]) -> anyhow::Result<usize> {
        let tx = self.conn.transaction()?;
        let mut n = 0;
        for id in ids {
            n += tx.execute("DELETE FROM tracks WHERE id = ?1", [id])?;
        }
        tx.execute("DELETE FROM albums WHERE id NOT IN (SELECT DISTINCT album_id FROM tracks WHERE album_id IS NOT NULL)", [])?;
        tx.execute("DELETE FROM artists WHERE id NOT IN (SELECT DISTINCT artist_id FROM tracks WHERE artist_id IS NOT NULL)
                    AND id NOT IN (SELECT DISTINCT artist_id FROM albums WHERE artist_id IS NOT NULL)", [])?;
        tx.commit()?;
        Ok(n)
    }

    // ------------------------------------------------------------------ history
    pub fn record_play(&self, track_id: i64, deck: &str, session: i64) -> anyhow::Result<()> {
        let t = now();
        self.conn.execute(
            "INSERT INTO history(track_id, deck, played_at, session) VALUES (?1, ?2, ?3, ?4)",
            params![track_id, deck, t, session],
        )?;
        self.conn.execute(
            "UPDATE tracks SET play_count = play_count + 1, last_played = ?2 WHERE id = ?1",
            params![track_id, t],
        )?;
        Ok(())
    }

    pub fn clear_history(&self) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
    }

    // ------------------------------------------------------------------ folders
    pub fn add_music_folder(&self, path: &Path) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO music_folders(path, added_at) VALUES (?1, ?2)",
            params![path.to_string_lossy(), now()],
        )?;
        Ok(())
    }
    pub fn remove_music_folder(&self, path: &str) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM music_folders WHERE path = ?1", [path])?;
        Ok(())
    }
    pub fn music_folders(&self) -> anyhow::Result<Vec<String>> {
        let mut st = self.conn.prepare("SELECT path FROM music_folders ORDER BY path")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(v)
    }

    // ------------------------------------------------------------------ MIDI / audio devices
    pub fn save_midi_profile(&self, name: &str, device_match: &str, mapping: &serde_json::Value) -> anyhow::Result<i64> {
        if name.trim().is_empty() {
            anyhow::bail!("profile name required");
        }
        let t = now();
        self.conn.execute(
            "INSERT INTO midi_profiles(name, device_match, mapping, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)
             ON CONFLICT(name) DO UPDATE SET device_match = excluded.device_match, mapping = excluded.mapping, updated_at = excluded.updated_at",
            params![name.trim(), device_match, serde_json::to_string(mapping)?, t],
        )?;
        Ok(self.conn.query_row("SELECT id FROM midi_profiles WHERE name = ?1", [name.trim()], |r| r.get(0))?)
    }

    pub fn midi_profiles(&self) -> anyhow::Result<Vec<MidiProfile>> {
        let mut st = self.conn.prepare("SELECT id, name, device_match, mapping, updated_at FROM midi_profiles ORDER BY name")?;
        let v = st
            .query_map([], |r| {
                let m: String = r.get(3)?;
                Ok(MidiProfile {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    device_match: r.get(2)?,
                    mapping: serde_json::from_str(&m).unwrap_or(serde_json::Value::Array(vec![])),
                    updated_at: r.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v)
    }

    pub fn delete_midi_profile(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM midi_profiles WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn remember_audio_device(&self, host: &str, name: &str, config: &serde_json::Value) -> anyhow::Result<()> {
        self.conn.execute(
            "INSERT INTO audio_devices(host, name, config, last_used) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(host, name) DO UPDATE SET config = excluded.config, last_used = excluded.last_used",
            params![host, name, serde_json::to_string(config)?, now()],
        )?;
        Ok(())
    }

    pub fn last_audio_device(&self) -> anyhow::Result<Option<(String, String, serde_json::Value)>> {
        Ok(self
            .conn
            .query_row("SELECT host, name, config FROM audio_devices ORDER BY last_used DESC LIMIT 1", [], |r| {
                let c: String = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, serde_json::from_str(&c).unwrap_or_default()))
            })
            .optional()?)
    }

    // ------------------------------------------------------------------ stats / backup
    pub fn stats(&self) -> anyhow::Result<LibraryStats> {
        let q = |sql: &str| -> anyhow::Result<i64> { Ok(self.conn.query_row(sql, [], |r| r.get(0))?) };
        Ok(LibraryStats {
            tracks: q("SELECT COUNT(*) FROM tracks")?,
            missing: q("SELECT COUNT(*) FROM tracks WHERE available = 0")?,
            analyzed: q("SELECT COUNT(*) FROM tracks WHERE analyzed = 1")?,
            playlists: q("SELECT COUNT(*) FROM playlists")?,
            artists: q("SELECT COUNT(*) FROM artists")?,
            albums: q("SELECT COUNT(*) FROM albums")?,
        })
    }

    /// Consistent online backup of the whole database to `dest`.
    pub fn backup_to(&self, dest: &Path) -> anyhow::Result<()> {
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p)?;
        }
        let tmp = dest.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        {
            let mut out = Connection::open(&tmp)?;
            let b = rusqlite::backup::Backup::new(&self.conn, &mut out)?;
            b.run_to_completion(256, std::time::Duration::from_millis(0), None)?;
        }
        std::fs::rename(&tmp, dest)?;
        Ok(())
    }

    /// Replaces the current library with a backup after validating it.
    pub fn restore_from(&mut self, src: &Path) -> anyhow::Result<()> {
        {
            let c = Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let v = schema::version(&c)?;
            if v < 1 || v > schema::CURRENT_VERSION {
                anyhow::bail!("not a NEXUS DJ library backup (schema v{v})");
            }
            let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
            if ok != "ok" {
                anyhow::bail!("backup is corrupted: {ok}");
            }
            let _: i64 = c.query_row("SELECT COUNT(*) FROM tracks", [], |r| r.get(0))?;
        }
        // Safety copy of the current state first.
        if self.db_path.to_string_lossy() != ":memory:" {
            let safety = self.db_path.with_extension("before-restore.db");
            self.backup_to(&safety)?;
        }
        self.conn.restore(rusqlite::DatabaseName::Main, src, None::<fn(rusqlite::backup::Progress)>)?;
        schema::migrate(&mut self.conn)?;
        self.mounted.clear();
        Ok(())
    }

    /// Runs `PRAGMA integrity_check` on the live database.
    pub fn integrity_check(&self) -> anyhow::Result<bool> {
        let ok: String = self.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(ok == "ok")
    }
}
