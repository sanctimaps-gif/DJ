//! Folder scanning / file import, content fingerprints, missing-file handling
//! and removable-volume synchronisation.

use crate::volumes::{self, VolumeInfo};
use crate::{now, Library};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct ScanReport {
    pub scanned: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub relinked: usize,
    pub failed: usize,
    pub cancelled: bool,
    pub added_ids: Vec<i64>,
    /// Files copied into the application's music folder.
    pub copied: usize,
}

/// Whether imported files are copied into the application's music folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyMode {
    /// Reference files where they are (default for internal disks).
    Never,
    /// Copy files located on removable volumes (USB keys, external drives).
    Removable,
    /// Copy every imported file.
    Always,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScanProgress {
    pub done: usize,
    pub total: usize,
    pub current: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct VolumeChanges {
    pub mounted: Vec<VolumeInfo>,
    pub unmounted: Vec<VolumeInfo>,
    pub tracks_restored: usize,
    pub tracks_unavailable: usize,
}

/// Fingerprint = xxh3-128 of (size, first 64 KiB, last 64 KiB). Fast even on
/// slow USB keys and robust to renames / moves.
pub fn content_hash(path: &Path) -> std::io::Result<String> {
    const CHUNK: usize = 64 * 1024;
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut h = xxhash_rust::xxh3::Xxh3::new();
    h.update(&size.to_le_bytes());
    let mut buf = vec![0u8; CHUNK];
    let n = f.read(&mut buf)?;
    h.update(&buf[..n]);
    if size > (2 * CHUNK) as u64 {
        f.seek(SeekFrom::Start(size - CHUNK as u64))?;
        let mut tail = Vec::with_capacity(CHUNK);
        f.take(CHUNK as u64).read_to_end(&mut tail)?;
        h.update(&tail);
    }
    Ok(format!("{:032x}", h.digest128()))
}

pub(crate) fn upsert_artist(conn: &Connection, name: &str) -> rusqlite::Result<Option<i64>> {
    let n = name.trim();
    if n.is_empty() {
        return Ok(None);
    }
    conn.execute("INSERT OR IGNORE INTO artists(name) VALUES (?1)", [n])?;
    conn.query_row("SELECT id FROM artists WHERE name = ?1", [n], |r| r.get(0)).map(Some)
}

pub(crate) fn upsert_album(conn: &Connection, title: &str, artist: Option<i64>) -> rusqlite::Result<Option<i64>> {
    let t = title.trim();
    if t.is_empty() {
        return Ok(None);
    }
    conn.execute("INSERT OR IGNORE INTO albums(title, artist_id) VALUES (?1, ?2)", params![t, artist])?;
    conn.query_row("SELECT id FROM albums WHERE title = ?1 AND artist_id IS ?2", params![t, artist], |r| r.get(0)).map(Some)
}

fn upsert_volume(conn: &Connection, v: &VolumeInfo) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO volumes(volume_key, label, last_mount, removable, total_bytes, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(volume_key) DO UPDATE SET label = excluded.label, last_mount = excluded.last_mount,
             removable = excluded.removable, total_bytes = excluded.total_bytes, last_seen = excluded.last_seen",
        params![v.key, v.label, v.mount_point, v.removable as i64, v.total_bytes as i64, now()],
    )?;
    conn.query_row("SELECT id FROM volumes WHERE volume_key = ?1", [&v.key], |r| r.get(0))
}

fn mtime(meta: &std::fs::Metadata) -> i64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn store_artwork(cache: &Path, art: &Option<(Vec<u8>, String)>) -> String {
    let Some((data, mime)) = art else { return String::new() };
    let hash = format!("{:016x}", xxhash_rust::xxh3::xxh3_64(data));
    let ext = match mime.as_str() {
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "jpg",
    };
    let p = cache.join("artwork").join(format!("{hash}.{ext}"));
    if !p.exists() && std::fs::write(&p, data).is_err() {
        return String::new();
    }
    hash
}

enum FileOutcome {
    Added(i64),
    Updated,
    Unchanged,
    Relinked,
}

impl Library {
    fn import_one(&self, path: &Path, vols: &[VolumeInfo]) -> anyhow::Result<FileOutcome> {
        let meta = std::fs::metadata(path)?;
        let size = meta.len() as i64;
        let mt = mtime(&meta);
        let path_s = path.to_string_lossy().to_string();
        let (volume_id, rel) = match volumes::volume_for_path(vols, path) {
            Some(v) => (Some(upsert_volume(&self.conn, v)?), volumes::relative_to(&v.mount_point, path)),
            None => (None, String::new()),
        };

        let existing: Option<(i64, i64, i64)> = self
            .conn
            .query_row("SELECT id, file_size, file_mtime FROM tracks WHERE path = ?1", [&path_s], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((id, s, m)) = existing {
            if s == size && m == mt {
                self.conn.execute("UPDATE tracks SET available = 1, volume_id = ?2, rel_path = ?3 WHERE id = ?1", params![id, volume_id, rel])?;
                return Ok(FileOutcome::Unchanged);
            }
            let hash = content_hash(path)?;
            self.write_metadata(id, path, size, mt, &hash)?;
            if s != size {
                self.conn.execute("UPDATE tracks SET analyzed = 0 WHERE id = ?1", [id])?;
            }
            return Ok(FileOutcome::Updated);
        }

        let hash = content_hash(path)?;
        // Same content at another, now-missing location → the file was moved.
        let moved: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM tracks WHERE content_hash = ?1 AND file_size = ?2 AND path <> ?3 ORDER BY available ASC LIMIT 1",
                params![hash, size, path_s],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = moved {
            let old: String = self.conn.query_row("SELECT path FROM tracks WHERE id = ?1", [id], |r| r.get(0))?;
            if !Path::new(&old).exists() {
                self.conn.execute(
                    "UPDATE tracks SET path = ?2, volume_id = ?3, rel_path = ?4, file_mtime = ?5, available = 1 WHERE id = ?1",
                    params![id, path_s, volume_id, rel, mt],
                )?;
                return Ok(FileOutcome::Relinked);
            }
        }

        self.conn.execute(
            "INSERT INTO tracks(path, volume_id, rel_path, file_size, file_mtime, content_hash, added_at, available)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)",
            params![path_s, volume_id, rel, size, mt, hash, now()],
        )?;
        let id = self.conn.last_insert_rowid();
        self.write_metadata(id, path, size, mt, &hash)?;
        Ok(FileOutcome::Added(id))
    }

    fn write_metadata(&self, id: i64, path: &Path, size: i64, mt: i64, hash: &str) -> anyhow::Result<()> {
        let md = nexus_media::read_metadata(path);
        let artist = upsert_artist(&self.conn, &md.artist)?;
        let album = upsert_album(&self.conn, &md.album, artist)?;
        let art = store_artwork(&self.cache_dir, &md.artwork);
        self.conn.execute(
            "UPDATE tracks SET title = ?2, artist_id = ?3, album_id = ?4, genre = ?5, year = ?6, track_number = ?7, comment = ?8,
                duration = CASE WHEN ?9 > 0 THEN ?9 ELSE duration END, bitrate = ?10, sample_rate = ?11, file_size = ?12,
                file_mtime = ?13, content_hash = ?14, artwork_hash = ?15, available = 1
             WHERE id = ?1",
            params![
                id,
                md.title,
                artist,
                album,
                md.genre,
                md.year,
                md.track_number,
                md.comment,
                md.duration_secs,
                md.bitrate_kbps,
                md.sample_rate,
                size,
                mt,
                hash,
                art
            ],
        )?;
        // Tag BPM / key are used as initial values until analysis runs.
        if md.tag_bpm.is_some() || md.tag_key.is_some() {
            let bpm: Option<f64> = self.conn.query_row("SELECT bpm FROM tracks WHERE id = ?1", [id], |r| r.get(0))?;
            if bpm.is_none() {
                let key = md.tag_key.as_deref().and_then(nexus_analysis::Key::parse);
                self.conn.execute(
                    "UPDATE tracks SET bpm = ?2, camelot = COALESCE(?3, camelot), key_name = COALESCE(?4, key_name) WHERE id = ?1",
                    params![id, md.tag_bpm, key.map(|k| k.camelot()), key.map(|k| k.short())],
                )?;
            }
        }
        Ok(())
    }

    /// Imports explicit files and/or recursively scans folders.
    pub fn import_paths(&mut self, paths: &[PathBuf], progress: &mut dyn FnMut(ScanProgress), cancel: &AtomicBool) -> anyhow::Result<ScanReport> {
        let vols = volumes::list_volumes();
        self.import_paths_on(paths, &vols, progress, cancel)
    }

    /// Same as [`import_paths`] with an explicit volume list.
    pub fn import_paths_on(&mut self, paths: &[PathBuf], vols: &[VolumeInfo], progress: &mut dyn FnMut(ScanProgress), cancel: &AtomicBool) -> anyhow::Result<ScanReport> {
        self.import_paths_with(paths, vols, CopyMode::Never, progress, cancel)
    }

    /// Imports, optionally copying the audio files into the application's own
    /// music folder first (so tracks stay playable once a USB key is removed).
    pub fn import_paths_with(&mut self, paths: &[PathBuf], vols: &[VolumeInfo], copy: CopyMode, progress: &mut dyn FnMut(ScanProgress), cancel: &AtomicBool) -> anyhow::Result<ScanReport> {
        let mut files: Vec<PathBuf> = Vec::new();
        for p in paths {
            if p.is_dir() {
                for e in walkdir::WalkDir::new(p).follow_links(false).into_iter().filter_map(|e| e.ok()) {
                    if cancel.load(Ordering::Relaxed) {
                        return Ok(ScanReport { cancelled: true, ..Default::default() });
                    }
                    let name = e.file_name().to_string_lossy();
                    if e.file_type().is_file() && !name.starts_with("._") && nexus_media::is_supported_path(e.path()) {
                        files.push(e.into_path());
                    }
                }
            } else if p.is_file() && nexus_media::is_supported_path(p) {
                files.push(p.clone());
            }
        }
        let mut report = ScanReport::default();
        let total = files.len();
        for chunk in files.chunks(100) {
            self.conn.execute_batch("BEGIN")?;
            for f in chunk {
                if cancel.load(Ordering::Relaxed) {
                    report.cancelled = true;
                    break;
                }
                report.scanned += 1;
                let wants_copy = match copy {
                    CopyMode::Never => false,
                    CopyMode::Always => true,
                    CopyMode::Removable => volumes::volume_for_path(vols, f).map(|v| v.removable).unwrap_or(false),
                } && !f.starts_with(self.music_dir());
                let mut target = f.clone();
                if wants_copy {
                    let existing: Option<i64> = self.conn.query_row("SELECT id FROM tracks WHERE path = ?1", [f.to_string_lossy()], |r| r.get(0)).optional()?;
                    let res = match existing {
                        Some(id) => self.copy_track_into_app_on(id, vols).map(|_| None),
                        None => self.copy_file_into_app(f).map(Some),
                    };
                    match res {
                        Ok(Some(p)) => {
                            report.copied += 1;
                            target = p;
                        }
                        Ok(None) => {
                            report.copied += 1;
                            report.unchanged += 1;
                            continue;
                        }
                        Err(e) => {
                            log::warn!("copy failed for {}: {e}", f.display());
                            report.failed += 1;
                            continue;
                        }
                    }
                }
                let f = &target;
                match self.import_one(f, vols) {
                    Ok(FileOutcome::Added(id)) => {
                        report.added += 1;
                        report.added_ids.push(id);
                    }
                    Ok(FileOutcome::Updated) => report.updated += 1,
                    Ok(FileOutcome::Unchanged) => report.unchanged += 1,
                    Ok(FileOutcome::Relinked) => report.relinked += 1,
                    Err(e) => {
                        log::warn!("import failed for {}: {e}", f.display());
                        report.failed += 1;
                    }
                }
            }
            self.conn.execute_batch("COMMIT")?;
            progress(ScanProgress { done: report.scanned, total, current: chunk.last().map(|p| p.display().to_string()).unwrap_or_default() });
            if report.cancelled {
                break;
            }
        }
        Ok(report)
    }

    /// Re-scans all registered music folders.
    pub fn refresh(&mut self, progress: &mut dyn FnMut(ScanProgress), cancel: &AtomicBool) -> anyhow::Result<ScanReport> {
        let folders: Vec<PathBuf> = self.music_folders()?.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect();
        let r = self.import_paths(&folders, progress, cancel)?;
        self.check_missing()?;
        Ok(r)
    }

    /// Verifies every track file; updates `available`. Returns (missing, restored).
    pub fn check_missing(&mut self) -> anyhow::Result<(usize, usize)> {
        let rows: Vec<(i64, String, bool)> = {
            let mut st = self.conn.prepare("SELECT id, path, available FROM tracks")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        let tx = self.conn.transaction()?;
        let (mut missing, mut restored) = (0, 0);
        for (id, p, avail) in rows {
            let exists = Path::new(&p).is_file();
            if exists != avail {
                tx.execute("UPDATE tracks SET available = ?2 WHERE id = ?1", params![id, exists as i64])?;
                if exists {
                    restored += 1;
                } else {
                    missing += 1;
                }
            }
        }
        tx.commit()?;
        Ok((missing, restored))
    }

    /// Diffs the current volume list against the last known one, marking
    /// tracks unavailable when a volume disappears and re-attaching them
    /// (possibly at a new mount point) when it comes back.
    pub fn sync_volumes(&mut self, current: &[VolumeInfo]) -> anyhow::Result<VolumeChanges> {
        let mut changes = VolumeChanges::default();
        let gone: Vec<VolumeInfo> = self.mounted.values().filter(|v| !current.iter().any(|c| c.key == v.key)).cloned().collect();
        for v in gone {
            self.mounted.remove(&v.key);
            let n = self.conn.execute(
                "UPDATE tracks SET available = 0 WHERE available = 1 AND volume_id = (SELECT id FROM volumes WHERE volume_key = ?1)",
                [&v.key],
            )?;
            changes.tracks_unavailable += n;
            changes.unmounted.push(v);
        }
        for v in current {
            let known = self.mounted.get(&v.key).map(|m| m.mount_point == v.mount_point).unwrap_or(false);
            if known {
                // refresh free space
                self.mounted.insert(v.key.clone(), v.clone());
                continue;
            }
            self.mounted.insert(v.key.clone(), v.clone());
            let exists: Option<i64> = self.conn.query_row("SELECT id FROM volumes WHERE volume_key = ?1", [&v.key], |r| r.get(0)).optional()?;
            if let Some(vid) = exists {
                upsert_volume(&self.conn, v)?;
                changes.tracks_restored += self.reattach_volume(vid, &v.mount_point)?;
            }
            changes.mounted.push(v.clone());
        }
        Ok(changes)
    }

    fn reattach_volume(&mut self, volume_id: i64, mount: &str) -> anyhow::Result<usize> {
        let rows: Vec<(i64, String, String, bool)> = {
            let mut st = self.conn.prepare("SELECT id, path, rel_path, available FROM tracks WHERE volume_id = ?1")?;
            let v = st.query_map([volume_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? != 0)))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        let tx = self.conn.transaction()?;
        let mut restored = 0;
        for (id, path, rel, avail) in rows {
            if rel.is_empty() {
                continue;
            }
            let new_path = volumes::join_relative(mount, &rel);
            let exists = new_path.is_file();
            let np = new_path.to_string_lossy().to_string();
            if exists {
                if np != path {
                    tx.execute("UPDATE OR IGNORE tracks SET path = ?2 WHERE id = ?1", params![id, np])?;
                }
                if !avail {
                    restored += 1;
                }
                tx.execute("UPDATE tracks SET available = 1 WHERE id = ?1", [id])?;
            } else if avail {
                tx.execute("UPDATE tracks SET available = 0 WHERE id = ?1", [id])?;
            }
        }
        tx.commit()?;
        Ok(restored)
    }

    /// Searches `root` for files matching missing tracks (by content
    /// fingerprint) and updates their paths.
    pub fn relocate_missing(&mut self, root: &Path, cancel: &AtomicBool) -> anyhow::Result<usize> {
        let missing: Vec<(i64, String, i64)> = {
            let mut st = self.conn.prepare("SELECT id, content_hash, file_size FROM tracks WHERE available = 0 AND content_hash <> ''")?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
            v
        };
        if missing.is_empty() {
            return Ok(0);
        }
        let sizes: std::collections::HashSet<i64> = missing.iter().map(|m| m.2).collect();
        let vols = volumes::list_volumes();
        let mut found = 0;
        for e in walkdir::WalkDir::new(root).into_iter().filter_map(|e| e.ok()) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if !e.file_type().is_file() || !nexus_media::is_supported_path(e.path()) {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            if !sizes.contains(&(meta.len() as i64)) {
                continue;
            }
            let Ok(h) = content_hash(e.path()) else { continue };
            if let Some((id, _, _)) = missing.iter().find(|m| m.1 == h) {
                let p = e.path().to_string_lossy().to_string();
                let (vid, rel) = match volumes::volume_for_path(&vols, e.path()) {
                    Some(v) => (Some(upsert_volume(&self.conn, v)?), volumes::relative_to(&v.mount_point, e.path())),
                    None => (None, String::new()),
                };
                if self.conn.execute(
                    "UPDATE OR IGNORE tracks SET path = ?2, volume_id = ?3, rel_path = ?4, available = 1 WHERE id = ?1",
                    params![id, p, vid, rel],
                )? > 0
                {
                    found += 1;
                }
            }
        }
        Ok(found)
    }

    /// Folder holding audio files copied into the application.
    pub fn music_dir(&self) -> PathBuf {
        self.cache_dir.parent().unwrap_or(&self.cache_dir).join("music")
    }

    /// Copies one file into the music folder (`music/<artist>/<file>`),
    /// reusing an identical copy if it already exists. Never touches the source.
    pub fn copy_file_into_app(&self, src: &Path) -> anyhow::Result<PathBuf> {
        let md = nexus_media::read_metadata(src);
        let clean = |s: &str| -> String {
            let c: String = s.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
            let c = c.trim().trim_matches('.').to_string();
            if c.is_empty() { "Artiste inconnu".to_string() } else { c.chars().take(80).collect() }
        };
        let dir = self.music_dir().join(clean(&md.artist));
        std::fs::create_dir_all(&dir)?;
        let name = src.file_name().ok_or_else(|| anyhow::anyhow!("invalid file name"))?.to_string_lossy().to_string();
        let src_hash = content_hash(src)?;
        let (stem, ext) = match name.rsplit_once('.') {
            Some((a, b)) => (a.to_string(), format!(".{b}")),
            None => (name.clone(), String::new()),
        };
        for i in 1..1000 {
            let cand = if i == 1 { dir.join(&name) } else { dir.join(format!("{stem} ({i}){ext}")) };
            if cand.exists() {
                if content_hash(&cand).map(|h| h == src_hash).unwrap_or(false) {
                    return Ok(cand);
                }
                continue;
            }
            let tmp = cand.with_extension("nexus-copy");
            std::fs::copy(src, &tmp)?;
            if content_hash(&tmp)? != src_hash {
                let _ = std::fs::remove_file(&tmp);
                anyhow::bail!("copy verification failed");
            }
            std::fs::rename(&tmp, &cand)?;
            return Ok(cand);
        }
        anyhow::bail!("too many files with the same name")
    }

    /// Copies an existing track's file into the app and points the track at
    /// the copy (cues, loops, playlists, analysis and history are kept).
    pub fn copy_track_into_app(&mut self, id: i64) -> anyhow::Result<PathBuf> {
        let vols = volumes::list_volumes();
        self.copy_track_into_app_on(id, &vols)
    }

    pub fn copy_track_into_app_on(&mut self, id: i64, vols: &[VolumeInfo]) -> anyhow::Result<PathBuf> {
        let src = self.track_path(id)?;
        if src.starts_with(self.music_dir()) {
            return Ok(src);
        }
        if !src.is_file() {
            anyhow::bail!("le fichier d'origine n'est pas accessible (support déconnecté ?)");
        }
        let dest = self.copy_file_into_app(&src)?;
        let (vid, rel) = match volumes::volume_for_path(vols, &dest) {
            Some(v) => (Some(upsert_volume(&self.conn, v)?), volumes::relative_to(&v.mount_point, &dest)),
            None => (None, String::new()),
        };
        let dp = dest.to_string_lossy().to_string();
        // Another library entry may already reference this exact copy.
        let other: Option<i64> = self.conn.query_row("SELECT id FROM tracks WHERE path = ?1 AND id <> ?2", params![dp, id], |r| r.get(0)).optional()?;
        if let Some(o) = other {
            self.conn.execute("UPDATE tracks SET path = path || '#merged' || id WHERE id = ?1", [o])?;
            self.conn.execute("UPDATE playlist_tracks SET track_id = ?1 WHERE track_id = ?2", params![id, o])?;
            self.conn.execute("DELETE FROM tracks WHERE id = ?1", [o])?;
        }
        self.conn.execute(
            "UPDATE tracks SET path = ?2, volume_id = ?3, rel_path = ?4, available = 1 WHERE id = ?1",
            params![id, dp, vid, rel],
        )?;
        Ok(dest)
    }

    /// Tracks currently loaded from a given mount point (for safe ejection).
    pub fn tracks_on_mount(&self, mount: &str) -> anyhow::Result<Vec<i64>> {
        let mut prefix = mount.to_string();
        if !prefix.ends_with('/') && !prefix.ends_with('\\') {
            prefix.push(std::path::MAIN_SEPARATOR);
        }
        let mut st = self.conn.prepare("SELECT id FROM tracks WHERE substr(path, 1, ?1) = ?2")?;
        let v = st.query_map(params![prefix.chars().count() as i64, prefix], |r| r.get(0))?.collect::<Result<Vec<i64>, _>>()?;
        Ok(v)
    }
}
