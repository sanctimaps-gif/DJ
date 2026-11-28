use nexus_dsp::MeterReading;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct Meter {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub clip: bool,
}

impl From<MeterReading> for Meter {
    fn from(m: MeterReading) -> Self {
        Self { peak_l: m.peak_l, peak_r: m.peak_r, rms_l: m.rms_l, rms_r: m.rms_r, clip: m.clip }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq)]
pub struct DeckStatus {
    pub loaded: bool,
    pub load_id: u64,
    pub track_id: i64,
    pub playing: bool,
    /// Seconds.
    pub position: f64,
    pub duration: f64,
    /// Effective playback speed (1.0 = original, negative when scratching back).
    pub speed: f64,
    /// Pitch fader value (fraction: 0.08 = +8 %).
    pub pitch: f64,
    pub pitch_range: f64,
    pub bpm: f64,
    pub current_bpm: f64,
    pub first_beat: f64,
    pub keylock: bool,
    pub key_shift: f64,
    pub cue_point: f64,
    pub loop_active: bool,
    pub loop_start: f64,
    pub loop_end: f64,
    pub loop_in_pending: f64,
    pub hot_cues: [f64; super::NUM_HOT_CUES],
    pub sync_lock: bool,
    pub quantize: bool,
    pub jog_touched: bool,
    pub vinyl_mode: bool,
    pub scratching: bool,
    pub end_reached: bool,
    pub slip: bool,
    pub slip_active: bool,
    /// Shadow playhead (s) while SLIP is engaged.
    pub slip_position: f64,
    pub braking: bool,
    pub beat_phase: f64,
    pub meter: Meter,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct MixerStatus {
    pub crossfader: f32,
    pub master: f32,
    pub cue_mix: f32,
    pub headphone: f32,
    pub master_meter: Meter,
    pub cue_meter: Meter,
    pub limiter_gain: f32,
    pub pfl: [bool; super::NUM_DECKS],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct EngineStatus {
    pub decks: [DeckStatus; super::NUM_DECKS],
    pub mixer: MixerStatus,
    /// Fraction of the callback period used by processing (EMA).
    pub dsp_load: f32,
    pub dsp_load_max: f32,
    pub frames_rendered: u64,
    pub sample_rate: u32,
}

/// Events generated in the audio thread that must be persisted / forwarded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RtEvent {
    HotCueSet { deck: usize, load_id: u64, slot: usize, position: f64 },
    HotCueDeleted { deck: usize, load_id: u64, slot: usize },
    CuePointSet { deck: usize, load_id: u64, position: f64 },
    LoopSet { deck: usize, load_id: u64, start: f64, end: f64 },
    TrackEnded { deck: usize, load_id: u64 },
    Started { deck: usize, load_id: u64 },
}
