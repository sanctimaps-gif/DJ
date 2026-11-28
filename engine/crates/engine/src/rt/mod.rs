//! Real-time side of the engine. Everything here runs inside the audio
//! callback: no allocation, no locks, no I/O, no syscalls besides the clock.

pub mod command;
pub mod deck;
pub mod engine;
pub mod mixer;
pub mod status;
pub mod track;

pub use command::*;
pub use engine::{AudioEngine, EngineHandles, FromF32, Routing, MAX_BLOCK};
pub use status::*;
pub use track::TrackBuffer;

pub const NUM_DECKS: usize = 2;
pub const NUM_HOT_CUES: usize = 8;
pub const FX_SLOTS: usize = 3;
