//! NEXUS DJ native engine.
//!
//! * [`rt`]: real-time audio graph (DeckEngine ×2, MixerEngine, EffectsEngine, meters)
//! * [`audio`]: AudioDeviceManager (CPAL), MasterOutput / CueMonitor routing, null backend
//! * [`protocol`]: JSON-lines IPC contract with the Electron main process
//! * [`controller`]: control thread (loading, library, analysis, volumes, MIDI)

pub mod rt;
