//! AudioDeviceManager: device enumeration, output streams (MasterOutput and
//! CueMonitor routing), failure detection and the null (silent) backend.
//!
//! CPAL streams are not `Send` on every platform, so they live on a dedicated
//! thread owned by [`DeviceThread`]; the rest of the engine talks to it via a
//! channel.

pub mod device;

pub use device::*;
