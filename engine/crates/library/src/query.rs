//! Track browsing: sources, multi-criteria sort, search and filters.

use crate::Library;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Source {
    #[default]
    Collection,
    Playlist { id: i64 },
    Favorites,
    History,
    Recent,
    Missing,
    Folder { path: String },
    Volume { key: String },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct SortSpec {
    pub column: String,
    #[serde(default)]
    pub desc: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct TrackQuery {
    pub source: Source,
    pub search: String,
    pub bpm_min: Option<f64>,
    pub bpm_max: Option<f64>,
    /// Camelot codes to keep (e.g. harmonic suggestions).
    pub camelot: Vec<String>,
    pub artist: Option<String>,
    pub genre: Option<String>,
    pub available_only: bool,
    pub sort: Vec<SortSpec>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct TrackRow {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<i64>,
    pub duration: f64,
    pub bpm: Option<f64>,
    pub camelot: String,
    pub key_name: String,
    pub rating: i64,
    pub favorite: bool,
    pub play_count: i64,
    pub last_played: Option<i64>,
    pub available: bool,
    pub analyzed: bool,
    pub artwork: String,
    pub comment: String,
    pub bitrate: Option<i64>,
    pub added_at: i64,
    /// Playlist entry id (playlist source) or history id (history source).
    pub entry_id: Option<i64>,
    /// Time of play (history source).
    pub played_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TrackPage {
    pub total: i64,
    pub rows: Vec<TrackRow>,
}

fn sort_expr(col: &str) -> Option<&'static str> {
    Some(match col {
        "title" => "t.title COLLATE NOCASE",
        "artist" => "ar.name COLLATE NOCASE",
        "album" => "al.title COLLATE NOCASE",
        "genre" => "t.genre COLLATE NOCASE",
        "year" => "t.year",
        "duration" => "t.duration",
        "bpm" => "t.bpm",
        "key" => "t.key_order",
        "camelot" => "CAST(rtrim(t.camelot,'ABab') AS INTEGER)|substr(t.camelot,-1)",
        "path" => "t.path",
        "added" => "t.added_at",
        "plays" => "t.play_count",
        "last_played" => "t.last_played",
        "rating" => "t.rating",
        "position" => "pos",
        "played_at" => "played_at",
        _ => return None,
    })
}

fn like_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('%');
    for c in s.chars() {
        if c == '%' || c == '_' || c == '\\' {
            o.push('\\');
        }
        o.push(c);
    }
    o.push('%');
    o
}

impl Library {
    pub fn query_tracks(&self, q: &TrackQuery) -> anyhow::Result<TrackPage> {
        let mut joins = String::new();
        let mut wh: Vec<String> = vec!["1 = 1".into()];
        let mut args: Vec<Value> = Vec::new();
        let mut extra_cols = "NULL AS entry_id, NULL AS played_at, 0 AS pos".to_string();
        let mut default_sort = "t.added_at DESC, t.id DESC".to_string();

        match &q.source {
            Source::Collection => {}
            Source::Playlist { id } => {
                joins.push_str(" JOIN playlist_tracks pt ON pt.track_id = t.id");
                wh.push("pt.playlist_id = ?".into());
                args.push(Value::Integer(*id));
                extra_cols = "pt.id AS entry_id, NULL AS played_at, pt.position AS pos".into();
                default_sort = "pt.position".into();
            }
            Source::Favorites => wh.push("t.favorite = 1".into()),
            Source::History => {
                joins.push_str(" JOIN history h ON h.track_id = t.id");
                extra_cols = "h.id AS entry_id, h.played_at AS played_at, 0 AS pos".into();
                default_sort = "h.played_at DESC, h.id DESC".into();
            }
            Source::Recent => {
                wh.push("t.last_played IS NOT NULL".into());
                default_sort = "t.last_played DESC".into();
            }
            Source::Missing => wh.push("t.available = 0".into()),
            Source::Folder { path } => {
                let mut p = path.clone();
                if !p.ends_with('/') && !p.ends_with('\\') {
                    p.push(std::path::MAIN_SEPARATOR);
                }
                wh.push("substr(t.path, 1, ?) = ?".into());
                args.push(Value::Integer(p.chars().count() as i64));
                args.push(Value::Text(p));
            }
            Source::Volume { key } => {
                joins.push_str(" JOIN volumes v ON v.id = t.volume_id");
                wh.push("v.volume_key = ?".into());
                args.push(Value::Text(key.clone()));
            }
        }

        for word in q.search.split_whitespace().take(8) {
            wh.push(
                "(t.title LIKE ? ESCAPE '\\' OR ar.name LIKE ? ESCAPE '\\' OR al.title LIKE ? ESCAPE '\\'
                  OR t.genre LIKE ? ESCAPE '\\' OR t.comment LIKE ? ESCAPE '\\' OR t.camelot = ? COLLATE NOCASE OR t.key_name = ?)"
                    .into(),
            );
            let l = like_escape(word);
            for _ in 0..5 {
                args.push(Value::Text(l.clone()));
            }
            args.push(Value::Text(word.to_string()));
            args.push(Value::Text(word.to_string()));
        }
        if let Some(b) = q.bpm_min {
            wh.push("t.bpm >= ?".into());
            args.push(Value::Real(b));
        }
        if let Some(b) = q.bpm_max {
            wh.push("t.bpm <= ?".into());
            args.push(Value::Real(b));
        }
        if !q.camelot.is_empty() {
            let ph = vec!["?"; q.camelot.len().min(24)].join(",");
            wh.push(format!("upper(t.camelot) IN ({ph})"));
            for c in q.camelot.iter().take(24) {
                args.push(Value::Text(c.to_ascii_uppercase()));
            }
        }
        if let Some(a) = q.artist.as_ref().filter(|a| !a.is_empty()) {
            wh.push("ar.name = ? COLLATE NOCASE".into());
            args.push(Value::Text(a.clone()));
        }
        if let Some(g) = q.genre.as_ref().filter(|g| !g.is_empty()) {
            wh.push("t.genre = ? COLLATE NOCASE".into());
            args.push(Value::Text(g.clone()));
        }
        if q.available_only {
            wh.push("t.available = 1".into());
        }

        let mut order: Vec<String> = Vec::new();
        for s in q.sort.iter().take(5) {
            if let Some(e) = sort_expr(&s.column) {
                let dir = if s.desc { "DESC" } else { "ASC" };
                // Apply direction to every '|'-separated part; NULLs last.
                for part in e.split('|') {
                    order.push(format!("({part}) IS NULL, {part} {dir}"));
                }
            }
        }
        let order = if order.is_empty() { default_sort } else { order.join(", ") + ", t.id" };

        let base = format!(
            "FROM tracks t LEFT JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id {joins} WHERE {}",
            wh.join(" AND ")
        );
        let total: i64 = self.conn.query_row(&format!("SELECT COUNT(*) {base}"), rusqlite::params_from_iter(args.iter()), |r| r.get(0))?;
        let limit = q.limit.unwrap_or(20_000).min(100_000);
        let offset = q.offset.unwrap_or(0);
        let sql = format!(
            "SELECT t.id, t.path, t.title, COALESCE(ar.name, ''), COALESCE(al.title, ''), t.genre, t.year, t.duration, t.bpm,
                    t.camelot, t.key_name, t.rating, t.favorite, t.play_count, t.last_played, t.available, t.analyzed,
                    t.artwork_hash, t.comment, t.bitrate, t.added_at, {extra_cols}
             {base} ORDER BY {order} LIMIT {limit} OFFSET {offset}"
        );
        let mut st = self.conn.prepare(&sql)?;
        let rows = st
            .query_map(rusqlite::params_from_iter(args.iter()), |r| {
                Ok(TrackRow {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    album: r.get(4)?,
                    genre: r.get(5)?,
                    year: r.get(6)?,
                    duration: r.get(7)?,
                    bpm: r.get(8)?,
                    camelot: r.get(9)?,
                    key_name: r.get(10)?,
                    rating: r.get(11)?,
                    favorite: r.get::<_, i64>(12)? != 0,
                    play_count: r.get(13)?,
                    last_played: r.get(14)?,
                    available: r.get::<_, i64>(15)? != 0,
                    analyzed: r.get::<_, i64>(16)? != 0,
                    artwork: r.get(17)?,
                    comment: r.get(18)?,
                    bitrate: r.get(19)?,
                    added_at: r.get(20)?,
                    entry_id: r.get(21)?,
                    played_at: r.get(22)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TrackPage { total, rows })
    }

    pub fn track(&self, id: i64) -> anyhow::Result<Option<TrackRow>> {
        let sql_id = id;
        let mut st = self.conn.prepare(
            "SELECT t.id, t.path, t.title, COALESCE(ar.name, ''), COALESCE(al.title, ''), t.genre, t.year, t.duration, t.bpm,
                    t.camelot, t.key_name, t.rating, t.favorite, t.play_count, t.last_played, t.available, t.analyzed,
                    t.artwork_hash, t.comment, t.bitrate, t.added_at
             FROM tracks t LEFT JOIN artists ar ON ar.id = t.artist_id LEFT JOIN albums al ON al.id = t.album_id WHERE t.id = ?1",
        )?;
        let mut rows = st.query_map([sql_id], |r| {
            Ok(TrackRow {
                id: r.get(0)?,
                path: r.get(1)?,
                title: r.get(2)?,
                artist: r.get(3)?,
                album: r.get(4)?,
                genre: r.get(5)?,
                year: r.get(6)?,
                duration: r.get(7)?,
                bpm: r.get(8)?,
                camelot: r.get(9)?,
                key_name: r.get(10)?,
                rating: r.get(11)?,
                favorite: r.get::<_, i64>(12)? != 0,
                play_count: r.get(13)?,
                last_played: r.get(14)?,
                available: r.get::<_, i64>(15)? != 0,
                analyzed: r.get::<_, i64>(16)? != 0,
                artwork: r.get(17)?,
                comment: r.get(18)?,
                bitrate: r.get(19)?,
                added_at: r.get(20)?,
                entry_id: None,
                played_at: None,
            })
        })?;
        Ok(rows.next().transpose()?)
    }

    pub fn track_id_for_path(&self, path: &std::path::Path) -> anyhow::Result<Option<i64>> {
        use rusqlite::OptionalExtension;
        Ok(self.conn.query_row("SELECT id FROM tracks WHERE path = ?1", [path.to_string_lossy()], |r| r.get(0)).optional()?)
    }

    /// Distinct values for filter drop-downs.
    pub fn distinct_values(&self, field: &str) -> anyhow::Result<Vec<String>> {
        let sql = match field {
            "artist" => "SELECT name FROM artists ORDER BY name COLLATE NOCASE",
            "genre" => "SELECT DISTINCT genre FROM tracks WHERE genre <> '' ORDER BY genre COLLATE NOCASE",
            "album" => "SELECT DISTINCT title FROM albums ORDER BY title COLLATE NOCASE",
            _ => anyhow::bail!("unknown field"),
        };
        let mut st = self.conn.prepare(sql)?;
        let v = st.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?;
        Ok(v)
    }
}
