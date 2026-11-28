use super::track::TrackBuffer;
use nexus_dsp::{EffectKind, EffectParams};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EqBand {
    Low,
    Mid,
    High,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XfAssign {
    A,
    Thru,
    B,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HotCueAction {
    /// Jump if set, store current position otherwise.
    Press,
    Release,
    Set(f64),
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JogMode {
    Vinyl,
    Cdj,
}

#[derive(Clone, Copy, Debug)]
pub struct TrackTiming {
    pub bpm: f64,
    pub first_beat: f64,
}

/// Commands sent from the control thread to the audio thread through a
/// lock-free SPSC ring buffer.
pub enum Command {
    Load {
        deck: usize,
        track: Arc<TrackBuffer>,
        load_id: u64,
        timing: TrackTiming,
        cue_point: f64,
        hot_cues: [f64; super::NUM_HOT_CUES],
        /// Saved loop restored on load (start, end) seconds; inactive.
        saved_loop: Option<(f64, f64)>,
        start_at: f64,
        play: bool,
    },
    Unload { deck: usize },
    Play { deck: usize, on: bool },
    TogglePlay { deck: usize },
    Cue { deck: usize, pressed: bool },
    SetCuePoint { deck: usize, pos: Option<f64> },
    Seek { deck: usize, pos: f64 },
    SeekRelative { deck: usize, delta: f64 },
    SetPitch { deck: usize, pitch: f64 },
    SetPitchRange { deck: usize, range: f64 },
    PitchBend { deck: usize, amount: f64 },
    SetKeylock { deck: usize, on: bool },
    SetKeyShift { deck: usize, semitones: f64 },
    JogTouch { deck: usize, touched: bool },
    /// Jog rotation in revolutions (+ = forward).
    JogMove { deck: usize, revolutions: f64 },
    JogSearch { deck: usize, revolutions: f64 },
    SetJogMode { deck: usize, mode: JogMode },
    Sync { deck: usize },
    SetSyncLock { deck: usize, on: bool },
    SetQuantize { deck: usize, on: bool },
    HotCue { deck: usize, slot: usize, action: HotCueAction },
    LoopIn { deck: usize },
    LoopOut { deck: usize },
    LoopToggle { deck: usize },
    AutoLoop { deck: usize, beats: f64 },
    LoopScale { deck: usize, factor: f64 },
    SetLoop { deck: usize, start: f64, end: f64, active: bool },
    LoopOff { deck: usize },
    BeatJump { deck: usize, beats: f64 },
    SetBeatGrid { deck: usize, bpm: f64, first_beat: f64 },
    SetSlip { deck: usize, on: bool },
    Brake { deck: usize, seconds: f64 },

    // Mixer
    SetGain { ch: usize, gain: f32 },
    SetEq { ch: usize, band: EqBand, gain: f32 },
    SetFilter { ch: usize, value: f32 },
    SetFilterResonance { ch: usize, value: f32 },
    SetVolume { ch: usize, value: f32 },
    SetPfl { ch: usize, on: bool },
    SetXfAssign { ch: usize, assign: XfAssign },
    SetCrossfader { value: f32 },
    SetCrossfaderCurve { curve: nexus_dsp::CrossfaderCurve, reverse: bool },
    SetMaster { value: f32 },
    SetCueMix { value: f32 },
    SetHeadphone { value: f32 },
    SetSplitCue { on: bool },
    SetLimiter { on: bool },
    /// Stem isolation (approximate, DSP-based): 0 vocal, 1 instrumental, 2 bass, 3 drums.
    SetStemMute { ch: usize, stem: usize, muted: bool },
    /// Installs (Some) or removes (None) the master recording tap.
    SetRecorder { tap: Option<rtrb::Producer<f32>> },

    // Effects (unit = deck index, slot 0..FX_SLOTS)
    SetFxKind { unit: usize, slot: usize, kind: EffectKind },
    SetFxEnabled { unit: usize, slot: usize, on: bool },
    SetFxParams { unit: usize, slot: usize, params: EffectParams },

    /// Test tone on master (device check), 0 = off.
    SetTestTone { freq: f32, level: f32 },
}
