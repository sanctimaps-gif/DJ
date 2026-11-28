//! NEXUS DJ — media layer: decoding (Symphonia), resampling (Rubato) and
//! tag / artwork reading (Lofty).
//!
//! Supported containers/codecs are those of Symphonia 0.5 with the `all`
//! feature set: MP3, WAV (PCM / float / ADPCM), FLAC, AIFF, AAC-LC (ADTS and
//! MP4/M4A), ALAC (M4A), Ogg Vorbis. HE-AAC (AAC+) is **not** supported by
//! Symphonia and is reported as an unsupported-codec error.

pub mod decode;
pub mod metadata;
pub mod resample;

pub use decode::{decode_file, probe_info, DecodeError, DecodedAudio, ProbeInfo};
pub use metadata::{read_metadata, TrackMetadata};

/// File extensions accepted by the library scanner.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["mp3", "wav", "wave", "flac", "aif", "aiff", "aifc", "aac", "m4a", "mp4", "alac", "ogg"];

pub fn is_supported_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}
