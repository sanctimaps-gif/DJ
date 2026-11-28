use lofty::prelude::*;
use lofty::probe::Probe;
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct TrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub comment: String,
    pub duration_secs: f64,
    pub bitrate_kbps: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    /// BPM stored in the tags (TBPM / tmpo), if any.
    pub tag_bpm: Option<f64>,
    /// Musical key stored in the tags (TKEY), if any.
    pub tag_key: Option<String>,
    #[serde(skip)]
    pub artwork: Option<(Vec<u8>, String)>,
}

/// Splits "Artist - Title.ext" style filenames.
fn from_filename(path: &Path) -> (String, String) {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").trim().to_string();
    if let Some((a, t)) = stem.split_once(" - ") {
        (a.trim().to_string(), t.trim().to_string())
    } else {
        (String::new(), stem)
    }
}

/// Reads tags/properties. Never fails: missing tags fall back to the file
/// name, unreadable files return defaults (title = file name).
pub fn read_metadata(path: &Path) -> TrackMetadata {
    let (fa, ft) = from_filename(path);
    let mut md = TrackMetadata { title: ft, artist: fa, ..Default::default() };
    let tagged = match Probe::open(path).and_then(|p| Ok(p.guess_file_type()?)).and_then(|p| p.read()) {
        Ok(t) => t,
        Err(e) => {
            log::debug!("lofty failed on {}: {e}", path.display());
            return md;
        }
    };
    let props = tagged.properties();
    md.duration_secs = props.duration().as_secs_f64();
    md.bitrate_kbps = props.audio_bitrate();
    md.sample_rate = props.sample_rate();
    md.channels = props.channels();

    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        let s = |o: Option<std::borrow::Cow<'_, str>>| o.map(|c| c.trim().to_string()).filter(|s| !s.is_empty());
        if let Some(t) = s(tag.title()) {
            md.title = t;
        }
        if let Some(a) = s(tag.artist()) {
            md.artist = a;
        }
        md.album = s(tag.album()).unwrap_or_default();
        md.genre = s(tag.genre()).unwrap_or_default();
        md.comment = s(tag.comment()).unwrap_or_default();
        md.year = tag.year();
        md.track_number = tag.track();
        md.tag_bpm = tag
            .get_string(&ItemKey::Bpm)
            .or_else(|| tag.get_string(&ItemKey::IntegerBpm))
            .and_then(|v| v.trim().replace(',', ".").parse::<f64>().ok())
            .filter(|b| *b > 20.0 && *b < 400.0);
        md.tag_key = tag.get_string(&ItemKey::InitialKey).map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        if let Some(pic) = tag.pictures().first() {
            let mime = pic.mime_type().map(|m| m.as_str().to_string()).unwrap_or_else(|| "image/jpeg".into());
            if pic.data().len() < 8 * 1024 * 1024 {
                md.artwork = Some((pic.data().to_vec(), mime));
            }
        }
    }
    md
}
