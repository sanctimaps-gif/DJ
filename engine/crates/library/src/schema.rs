//! Database schema and forward-only migrations.

use rusqlite::Connection;

/// Each entry upgrades the schema from version `index` to `index + 1`.
pub const MIGRATIONS: &[&str] = &[
    // v1 — initial schema
    r#"
    CREATE TABLE volumes (
        id           INTEGER PRIMARY KEY,
        volume_key   TEXT NOT NULL UNIQUE,
        label        TEXT NOT NULL DEFAULT '',
        last_mount   TEXT NOT NULL DEFAULT '',
        removable    INTEGER NOT NULL DEFAULT 0,
        total_bytes  INTEGER NOT NULL DEFAULT 0,
        last_seen    INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE artists (
        id    INTEGER PRIMARY KEY,
        name  TEXT NOT NULL UNIQUE COLLATE NOCASE
    );
    CREATE TABLE albums (
        id         INTEGER PRIMARY KEY,
        title      TEXT NOT NULL COLLATE NOCASE,
        artist_id  INTEGER REFERENCES artists(id) ON DELETE SET NULL,
        UNIQUE(title, artist_id)
    );
    CREATE TABLE tracks (
        id            INTEGER PRIMARY KEY,
        path          TEXT NOT NULL UNIQUE,
        volume_id     INTEGER REFERENCES volumes(id) ON DELETE SET NULL,
        rel_path      TEXT NOT NULL DEFAULT '',
        file_size     INTEGER NOT NULL DEFAULT 0,
        file_mtime    INTEGER NOT NULL DEFAULT 0,
        content_hash  TEXT NOT NULL DEFAULT '',
        title         TEXT NOT NULL DEFAULT '',
        artist_id     INTEGER REFERENCES artists(id) ON DELETE SET NULL,
        album_id      INTEGER REFERENCES albums(id) ON DELETE SET NULL,
        genre         TEXT NOT NULL DEFAULT '',
        year          INTEGER,
        track_number  INTEGER,
        comment       TEXT NOT NULL DEFAULT '',
        duration      REAL NOT NULL DEFAULT 0,
        bitrate       INTEGER,
        sample_rate   INTEGER,
        bpm           REAL,
        camelot       TEXT NOT NULL DEFAULT '',
        key_name      TEXT NOT NULL DEFAULT '',
        key_order     INTEGER,
        rating        INTEGER NOT NULL DEFAULT 0,
        favorite      INTEGER NOT NULL DEFAULT 0,
        play_count    INTEGER NOT NULL DEFAULT 0,
        last_played   INTEGER,
        available     INTEGER NOT NULL DEFAULT 1,
        analyzed      INTEGER NOT NULL DEFAULT 0,
        artwork_hash  TEXT NOT NULL DEFAULT '',
        added_at      INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX idx_tracks_artist ON tracks(artist_id);
    CREATE INDEX idx_tracks_album ON tracks(album_id);
    CREATE INDEX idx_tracks_bpm ON tracks(bpm);
    CREATE INDEX idx_tracks_camelot ON tracks(camelot);
    CREATE INDEX idx_tracks_volume ON tracks(volume_id, rel_path);
    CREATE INDEX idx_tracks_hash ON tracks(content_hash);
    CREATE INDEX idx_tracks_last_played ON tracks(last_played);

    CREATE TABLE analysis (
        track_id         INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
        version          INTEGER NOT NULL,
        bpm_detected     REAL,
        bpm_corrected    REAL,
        bpm_confidence   REAL,
        first_beat       REAL,
        grid_corrected   REAL,
        key_detected     TEXT NOT NULL DEFAULT '',
        key_corrected    TEXT,
        key_confidence   REAL,
        loudness_db      REAL,
        peak             REAL,
        transients       BLOB,
        analyzed_at      INTEGER NOT NULL
    );
    CREATE TABLE hot_cues (
        id        INTEGER PRIMARY KEY,
        track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        slot      INTEGER NOT NULL CHECK(slot >= 0 AND slot < 16),
        position  REAL NOT NULL,
        color     TEXT NOT NULL DEFAULT '',
        name      TEXT NOT NULL DEFAULT '',
        UNIQUE(track_id, slot)
    );
    CREATE TABLE loops (
        id        INTEGER PRIMARY KEY,
        track_id  INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        slot      INTEGER NOT NULL CHECK(slot >= 0 AND slot < 16),
        start     REAL NOT NULL,
        end       REAL NOT NULL CHECK(end > start),
        name      TEXT NOT NULL DEFAULT '',
        color     TEXT NOT NULL DEFAULT '',
        UNIQUE(track_id, slot)
    );
    CREATE TABLE playlists (
        id          INTEGER PRIMARY KEY,
        name        TEXT NOT NULL,
        parent_id   INTEGER REFERENCES playlists(id) ON DELETE CASCADE,
        position    INTEGER NOT NULL DEFAULT 0,
        created_at  INTEGER NOT NULL
    );
    CREATE TABLE playlist_tracks (
        id           INTEGER PRIMARY KEY,
        playlist_id  INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
        track_id     INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        position     INTEGER NOT NULL
    );
    CREATE INDEX idx_pt_playlist ON playlist_tracks(playlist_id, position);
    CREATE TABLE history (
        id         INTEGER PRIMARY KEY,
        track_id   INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
        deck       TEXT NOT NULL DEFAULT '',
        played_at  INTEGER NOT NULL,
        session    INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX idx_history_time ON history(played_at);
    CREATE TABLE settings (
        key    TEXT PRIMARY KEY,
        value  TEXT NOT NULL
    );
    CREATE TABLE audio_devices (
        id         INTEGER PRIMARY KEY,
        host       TEXT NOT NULL,
        name       TEXT NOT NULL,
        config     TEXT NOT NULL DEFAULT '{}',
        last_used  INTEGER NOT NULL DEFAULT 0,
        UNIQUE(host, name)
    );
    CREATE TABLE midi_profiles (
        id            INTEGER PRIMARY KEY,
        name          TEXT NOT NULL UNIQUE,
        device_match  TEXT NOT NULL DEFAULT '',
        mapping       TEXT NOT NULL DEFAULT '[]',
        created_at    INTEGER NOT NULL,
        updated_at    INTEGER NOT NULL
    );
    CREATE TABLE music_folders (
        id        INTEGER PRIMARY KEY,
        path      TEXT NOT NULL UNIQUE,
        added_at  INTEGER NOT NULL
    );
    "#,
    // v2 — persistent main cue point per track
    r#"
    ALTER TABLE tracks ADD COLUMN cue_point REAL NOT NULL DEFAULT 0;
    "#,
];

pub const CURRENT_VERSION: i64 = MIGRATIONS.len() as i64;

pub fn version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
}

/// Applies all pending migrations inside a transaction each.
pub fn migrate(conn: &mut Connection) -> anyhow::Result<i64> {
    let mut v = version(conn)?;
    if v > CURRENT_VERSION {
        anyhow::bail!("database schema v{v} is newer than this application (v{CURRENT_VERSION})");
    }
    while (v as usize) < MIGRATIONS.len() {
        let tx = conn.transaction()?;
        tx.execute_batch(MIGRATIONS[v as usize])?;
        tx.pragma_update(None, "user_version", v + 1)?;
        tx.commit()?;
        log::info!("database migrated to v{}", v + 1);
        v += 1;
    }
    Ok(v)
}
