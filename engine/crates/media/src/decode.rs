use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use symphonia::core::audio::{AudioBufferRef, SampleBuffer};
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Decoded stereo audio, planar f32.
#[derive(Clone, Debug, Default)]
pub struct DecodedAudio {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    /// Sample rate of `left`/`right` (after optional resampling).
    pub sample_rate: u32,
    /// Original file sample rate.
    pub source_sample_rate: u32,
    pub source_channels: u16,
    /// Number of packets that failed to decode and were skipped.
    pub corrupt_packets: u32,
    pub codec: String,
}

impl DecodedAudio {
    pub fn frames(&self) -> usize {
        self.left.len()
    }
    pub fn duration_secs(&self) -> f64 {
        if self.sample_rate == 0 { 0.0 } else { self.left.len() as f64 / self.sample_rate as f64 }
    }
    /// Mono mix (used by analysis).
    pub fn mono(&self) -> Vec<f32> {
        self.left.iter().zip(self.right.iter()).map(|(l, r)| 0.5 * (l + r)).collect()
    }
}

#[derive(Debug)]
pub enum DecodeError {
    NotFound(String),
    Unsupported(String),
    Corrupt(String),
    Cancelled,
    Io(String),
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DecodeError::NotFound(p) => write!(f, "file not found: {p}"),
            DecodeError::Unsupported(m) => write!(f, "unsupported format: {m}"),
            DecodeError::Corrupt(m) => write!(f, "corrupted file: {m}"),
            DecodeError::Cancelled => write!(f, "decoding cancelled"),
            DecodeError::Io(m) => write!(f, "I/O error: {m}"),
        }
    }
}
impl std::error::Error for DecodeError {}

impl DecodeError {
    pub fn code(&self) -> &'static str {
        match self {
            DecodeError::NotFound(_) => "not_found",
            DecodeError::Unsupported(_) => "unsupported",
            DecodeError::Corrupt(_) => "corrupt",
            DecodeError::Cancelled => "cancelled",
            DecodeError::Io(_) => "io",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProbeInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_secs: Option<f64>,
    pub codec: String,
}

fn open(path: &Path) -> Result<(Box<dyn symphonia::core::formats::FormatReader>, u32), DecodeError> {
    let file = File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => DecodeError::NotFound(path.display().to_string()),
        _ => DecodeError::Io(e.to_string()),
    })?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| match e {
            SymError::Unsupported(m) => DecodeError::Unsupported(m.to_string()),
            SymError::IoError(e) => DecodeError::Io(e.to_string()),
            other => DecodeError::Corrupt(other.to_string()),
        })?;
    let format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| DecodeError::Unsupported("no audio track".into()))?;
    let id = track.id;
    Ok((format, id))
}

fn codec_name(codec: symphonia::core::codecs::CodecType) -> String {
    symphonia::default::get_codecs()
        .get_codec(codec)
        .map(|d| d.short_name.to_string())
        .unwrap_or_else(|| format!("{codec}"))
}

/// Reads stream parameters without decoding.
pub fn probe_info(path: &Path) -> Result<ProbeInfo, DecodeError> {
    let (format, id) = open(path)?;
    let track = format.tracks().iter().find(|t| t.id == id).unwrap();
    let p = &track.codec_params;
    let sr = p.sample_rate.unwrap_or(0);
    let duration = match (p.n_frames, p.sample_rate) {
        (Some(n), Some(sr)) if sr > 0 => Some(n as f64 / sr as f64),
        _ => None,
    };
    Ok(ProbeInfo {
        sample_rate: sr,
        channels: p.channels.map(|c| c.count() as u16).unwrap_or(0),
        duration_secs: duration,
        codec: codec_name(p.codec),
    })
}

/// Decodes a whole file to planar stereo f32.
///
/// * `target_sr`: if `Some(sr)` and different from the file rate, the audio is
///   resampled with a high-quality sinc resampler.
/// * `cancel`: checked between packets; set it to abort a load.
///
/// Corrupted packets are skipped (counted in `corrupt_packets`); a file that
/// yields no audio at all is reported as `Corrupt`.
pub fn decode_file(path: &Path, target_sr: Option<u32>, cancel: Option<&AtomicBool>) -> Result<DecodedAudio, DecodeError> {
    let (mut format, track_id) = open(path)?;
    let track = format.tracks().iter().find(|t| t.id == track_id).unwrap().clone();
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| DecodeError::Unsupported(e.to_string()))?;

    let codec = codec_name(track.codec_params.codec);
    let mut out = DecodedAudio { codec, ..Default::default() };
    if let Some(n) = track.codec_params.n_frames {
        let n = (n as usize).min(48_000 * 60 * 90);
        out.left.reserve(n);
        out.right.reserve(n);
    }
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut sr = track.codec_params.sample_rate.unwrap_or(0);
    let mut channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(0);
    let mut consecutive_errors = 0u32;

    loop {
        if let Some(c) = cancel {
            if c.load(Ordering::Relaxed) {
                return Err(DecodeError::Cancelled);
            }
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(SymError::IoError(e)) => {
                if out.left.is_empty() {
                    return Err(DecodeError::Io(e.to_string()));
                }
                break;
            }
            Err(e) => {
                out.corrupt_packets += 1;
                consecutive_errors += 1;
                if consecutive_errors > 200 {
                    if out.left.is_empty() {
                        return Err(DecodeError::Corrupt(e.to_string()));
                    }
                    break;
                }
                continue;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded: AudioBufferRef = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) | Err(SymError::IoError(_)) => {
                out.corrupt_packets += 1;
                consecutive_errors += 1;
                if consecutive_errors > 200 {
                    break;
                }
                continue;
            }
            Err(e) => {
                if out.left.is_empty() {
                    return Err(DecodeError::Corrupt(e.to_string()));
                }
                break;
            }
        };
        consecutive_errors = 0;
        let spec = *decoded.spec();
        sr = spec.rate;
        channels = spec.channels.count();
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        let need = frames as u64 * channels as u64;
        if sample_buf.as_ref().map(|b| (b.capacity() as u64) < need).unwrap_or(true) {
            sample_buf = Some(SampleBuffer::<f32>::new(decoded.capacity() as u64, spec));
        }
        let buf = sample_buf.as_mut().unwrap();
        buf.copy_interleaved_ref(decoded);
        let s = buf.samples();
        match channels {
            0 => {}
            1 => {
                for &v in &s[..frames] {
                    out.left.push(v);
                    out.right.push(v);
                }
            }
            c => {
                for f in 0..frames {
                    out.left.push(s[f * c]);
                    out.right.push(s[f * c + 1]);
                }
            }
        }
    }

    if out.left.is_empty() || sr == 0 {
        return Err(DecodeError::Corrupt("no decodable audio".into()));
    }
    // Sanitize (NaN/inf from broken streams).
    for v in out.left.iter_mut().chain(out.right.iter_mut()) {
        if !v.is_finite() {
            *v = 0.0;
        }
    }
    out.source_sample_rate = sr;
    out.source_channels = channels as u16;
    out.sample_rate = sr;
    if let Some(t) = target_sr {
        if t != sr && t > 0 {
            let (l, r) = crate::resample::resample_stereo(&out.left, &out.right, sr, t, cancel)?;
            out.left = l;
            out.right = r;
            out.sample_rate = t;
        }
    }
    out.left.shrink_to_fit();
    out.right.shrink_to_fit();
    Ok(out)
}
