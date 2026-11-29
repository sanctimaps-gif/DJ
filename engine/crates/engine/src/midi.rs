//! MIDI controller support: device discovery (midir), message parsing,
//! user-editable mappings and MIDI-learn.
//!
//! A mapping entry binds (message type, channel, data1) to an action name.
//! Mappings are stored as JSON in the `midi_profiles` table.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MsgKind {
    NoteOn,
    NoteOff,
    Cc,
    PitchBend,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct MidiMessage {
    pub kind: MsgKind,
    pub channel: u8,
    pub data1: u8,
    pub value: u8,
    /// 14-bit value for pitch bend.
    pub value14: u16,
}

pub fn parse(bytes: &[u8]) -> Option<MidiMessage> {
    let status = *bytes.first()?;
    let ch = status & 0x0F;
    let d1 = *bytes.get(1).unwrap_or(&0);
    let d2 = *bytes.get(2).unwrap_or(&0);
    let kind = match status & 0xF0 {
        0x90 if d2 == 0 => MsgKind::NoteOff,
        0x90 => MsgKind::NoteOn,
        0x80 => MsgKind::NoteOff,
        0xB0 => MsgKind::Cc,
        0xE0 => MsgKind::PitchBend,
        _ => return None,
    };
    let value14 = ((d2 as u16) << 7) | d1 as u16;
    let (data1, value) = if kind == MsgKind::PitchBend { (0, d2) } else { (d1, d2) };
    Some(MidiMessage { kind, channel: ch, data1, value, value14 })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ControlType {
    /// Momentary button (press / release).
    #[default]
    Button,
    /// Absolute knob / fader 0..127 (or 14-bit pitch bend).
    Absolute,
    /// Relative encoder, two's complement (1..63 = +, 65..127 = -).
    RelativeTwos,
    /// Relative encoder centered on 64.
    RelativeOffset,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MappingEntry {
    /// "note" (note on/off) | "cc" | "pitchbend"
    pub kind: String,
    pub channel: u8,
    #[serde(default)]
    pub data1: u8,
    pub action: String,
    #[serde(default)]
    pub control: ControlType,
    #[serde(default)]
    pub invert: bool,
    /// Revolutions per encoder tick (jog wheels); default 1/128.
    #[serde(default)]
    pub scale: Option<f64>,
    /// 14-bit control: MSB on `data1`, LSB on `data1 + 0x20` (Pioneer faders).
    #[serde(default)]
    pub msb14: bool,
    /// Send LED feedback for this button (controller output).
    #[serde(default)]
    pub led: bool,
}

/// Built-in controller profiles (auto-selected by device name).
pub const BUILTIN_PROFILES: &[&str] = &[include_str!("../profiles/pioneer-ddj-400.json"), include_str!("../profiles/pioneer-ddj-flx4.json")];

fn builtin_json(port: &str) -> Option<serde_json::Value> {
    let all: Vec<serde_json::Value> = BUILTIN_PROFILES.iter().filter_map(|p| serde_json::from_str(p).ok()).collect();
    let lp = port.to_lowercase();
    let exact = all.iter().find(|v| {
        let dm = v["device_match"].as_str().unwrap_or("").to_lowercase();
        !dm.is_empty() && lp.contains(&dm)
    });
    // Other Pioneer DDJ names (driver variants, "PIONEER DDJ…", DDJ-SB3…): same core layout as the DDJ-400.
    exact.or_else(|| if lp.contains("ddj") || lp.contains("pioneer") { all.first() } else { None }).cloned()
}

/// Returns (profile name, mapping) of a built-in profile matching the port name.
pub fn builtin_for(port: &str) -> Option<(String, Vec<MappingEntry>)> {
    let v = builtin_json(port)?;
    let map: Vec<MappingEntry> = serde_json::from_value(v["mapping"].clone()).ok()?;
    Some((v["name"].as_str().unwrap_or("Contrôleur").to_string(), map))
}

/// Level meter outputs (deck, MIDI channel, cc) of a built-in profile, by profile name.
pub fn builtin_vu(profile: &str) -> Vec<(usize, u8, u8)> {
    if profile.is_empty() {
        return vec![];
    }
    for p in BUILTIN_PROFILES {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(p) else { continue };
        if v["name"].as_str() == Some(profile) {
            return v["vu_meter"]
                .as_array()
                .map(|a| a.iter().map(|x| (x["deck"].as_u64().unwrap_or(9) as usize, x["channel"].as_u64().unwrap_or(0) as u8, x["cc"].as_u64().unwrap_or(2) as u8)).collect())
                .unwrap_or_default();
        }
    }
    vec![]
}

/// The default built-in profile (Pioneer DDJ-400).
pub fn default_builtin() -> (String, Vec<MappingEntry>) {
    let v: serde_json::Value = serde_json::from_str(BUILTIN_PROFILES[0]).expect("builtin profile");
    (v["name"].as_str().unwrap_or("").to_string(), serde_json::from_value(v["mapping"].clone()).unwrap_or_default())
}

/// Recognizes a Pioneer DDJ by what it sends (whatever the port name):
/// jog wheels (cc 0x21/0x22 around 64) or jog touch / PLAY / CUE notes on decks 1-2.
pub fn looks_like_ddj(m: &MidiMessage) -> bool {
    m.channel <= 1
        && match m.kind {
            MsgKind::Cc => (m.data1 == 0x21 || m.data1 == 0x22) && (56..=72).contains(&m.value) && m.value != 64,
            MsgKind::NoteOn => m.data1 == 0x36 || m.data1 == 0x0B || m.data1 == 0x0C,
            _ => false,
        }
}

/// SysEx sent to a built-in controller when it is connected (Pioneer: "send
/// me the current position of every knob and fader").
pub fn builtin_init_sysex(port: &str) -> Option<Vec<u8>> {
    serde_json::from_value(builtin_json(port)?["init_sysex"].clone()).ok()
}

/// Soft takeover ("pickup") for absolute controls whose value can change
/// without the hardware (SYNC changes the tempo, the mouse moves a fader):
/// the hardware takes over only once it reaches the software value.
#[derive(Default)]
pub struct Pickup {
    /// action -> (last value applied, when, last hardware value, waiting)
    state: std::collections::HashMap<String, (f32, std::time::Instant, f32, bool)>,
}

impl Pickup {
    /// `sw`: current software value in the same 0..1 space as `hw`.
    /// Returns (apply, pickup just engaged).
    pub fn take(&mut self, action: &str, hw: f32, sw: Option<f32>) -> (bool, bool) {
        let now = std::time::Instant::now();
        let e = self.state.get(action).copied();
        let apply = match (e, sw) {
            (None, _) | (_, None) => true,
            (Some((applied, at, prev_hw, _)), Some(sw)) => {
                now.duration_since(at).as_millis() < 400
                    || (applied - sw).abs() < 0.01
                    || (hw - sw).abs() < 0.03
                    || (prev_hw - sw) * (hw - sw) <= 0.0
            }
        };
        let was_waiting = e.map(|x| x.3).unwrap_or(false);
        if apply {
            self.state.insert(action.to_string(), (hw, now, hw, false));
        } else if let Some(x) = self.state.get_mut(action) {
            x.2 = hw;
            x.3 = true;
        }
        (apply, !apply && !was_waiting)
    }
}

impl MappingEntry {
    pub fn matches(&self, m: &MidiMessage) -> bool {
        let k = match m.kind {
            MsgKind::NoteOn | MsgKind::NoteOff => "note",
            MsgKind::Cc => "cc",
            MsgKind::PitchBend => "pitchbend",
        };
        self.kind == k && self.channel == m.channel && (m.kind == MsgKind::PitchBend || self.data1 == m.data1)
    }
}

/// Value delivered to an action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ActionValue {
    Pressed(bool),
    /// Normalized 0..1.
    Absolute(f32),
    /// Encoder steps (signed).
    Relative(i32),
}

pub fn value_for(entry: &MappingEntry, m: &MidiMessage) -> ActionValue {
    match entry.control {
        ControlType::Button => ActionValue::Pressed(m.kind == MsgKind::NoteOn || (m.kind == MsgKind::Cc && m.value >= 64)),
        ControlType::Absolute => {
            let v = if m.kind == MsgKind::PitchBend { m.value14 as f32 / 16383.0 } else { m.value as f32 / 127.0 };
            ActionValue::Absolute(if entry.invert { 1.0 - v } else { v })
        }
        ControlType::RelativeTwos => {
            let v = m.value as i32;
            let s = if v >= 64 { v - 128 } else { v };
            ActionValue::Relative(if entry.invert { -s } else { s })
        }
        ControlType::RelativeOffset => {
            let s = m.value as i32 - 64;
            ActionValue::Relative(if entry.invert { -s } else { s })
        }
    }
}

/// All action names that a mapping can target (documented in docs/MIDI.md).
pub fn action_names() -> Vec<String> {
    let mut v = Vec::new();
    for d in ["a", "b"] {
        for a in [
            "play", "cue", "sync", "sync_lock", "keylock", "pfl", "jog", "jog_touch", "jog_search", "pitch", "bend_up", "bend_down",
            "eq_high", "eq_mid", "eq_low", "gain", "filter", "volume", "loop_in", "loop_out", "loop_toggle", "loop_halve", "loop_double",
            "auto_loop_4", "auto_loop_8", "beatjump_back", "beatjump_fwd", "load", "start", "slip", "brake",
        ] {
            v.push(format!("deck.{d}.{a}"));
        }
        for i in 1..=8 {
            v.push(format!("deck.{d}.hotcue.{i}"));
            v.push(format!("deck.{d}.hotcue_delete.{i}"));
        }
        for b in ["0.25", "0.5", "1", "2", "4", "8", "16", "32"] {
            v.push(format!("deck.{d}.loop.{b}"));
        }
        for b in ["-8", "-4", "-2", "-1", "1", "2", "4", "8"] {
            v.push(format!("deck.{d}.jump.{b}"));
        }
        for s in 1..=3 {
            v.push(format!("fx.{d}.{s}.on"));
            v.push(format!("fx.{d}.{s}.wet"));
            v.push(format!("fx.{d}.{s}.p1"));
        }
    }
    for a in ["mixer.crossfader", "mixer.master", "mixer.cue_mix", "mixer.headphone", "browser.scroll", "browser.up", "browser.down", "browser.load_focused"] {
        v.push(a.to_string());
    }
    v
}

#[derive(Clone, Debug, Serialize)]
pub struct MidiPort {
    pub name: String,
    pub connected: bool,
}

/// Holds open MIDI input connections.
pub struct MidiManager {
    conns: Vec<(String, midir::MidiInputConnection<()>)>,
    outs: Vec<(String, midir::MidiOutputConnection)>,
}

impl MidiManager {
    pub fn new() -> Self {
        Self { conns: Vec::new(), outs: Vec::new() }
    }

    pub fn available_ports() -> Vec<String> {
        let Ok(mi) = midir::MidiInput::new("nexus-dj-scan") else { return vec![] };
        mi.ports().iter().filter_map(|p| mi.port_name(p).ok()).filter(|n| !n.contains("Midi Through")).collect()
    }

    pub fn connected(&self) -> Vec<String> {
        self.conns.iter().map(|c| c.0.clone()).collect()
    }

    /// Sends bytes to the output port of a controller (same name as its input;
    /// Windows may add a suffix, so the first word is compared too).
    pub fn send(&mut self, port: &str, bytes: &[u8]) {
        let first = |n: &str| n.split_whitespace().next().unwrap_or("").to_lowercase();
        for (n, c) in self.outs.iter_mut() {
            if n == port || first(n) == first(port) {
                let _ = c.send(bytes);
            }
        }
    }

    /// Sends bytes to every connected controller output.
    pub fn send_all(&mut self, bytes: &[u8]) {
        for (_, c) in self.outs.iter_mut() {
            let _ = c.send(bytes);
        }
    }

    pub fn output_names(&self) -> Vec<String> {
        self.outs.iter().map(|o| o.0.clone()).collect()
    }

    pub fn has_outputs(&self) -> bool {
        !self.outs.is_empty()
    }

    fn refresh_outputs(&mut self) {
        let Ok(mo) = midir::MidiOutput::new("nexus-dj-scan-out") else { return };
        let names: Vec<String> = mo.ports().iter().filter_map(|p| mo.port_name(p).ok()).filter(|n| !n.contains("Midi Through")).collect();
        self.outs.retain(|(n, _)| names.contains(n));
        for name in names {
            if self.outs.iter().any(|c| c.0 == name) {
                continue;
            }
            let Ok(mo) = midir::MidiOutput::new("nexus-dj-out") else { continue };
            let Some(port) = mo.ports().into_iter().find(|p| mo.port_name(p).ok().as_deref() == Some(name.as_str())) else { continue };
            match mo.connect(&port, "nexus-dj-out") {
                Ok(c) => self.outs.push((name, c)),
                Err(e) => log::warn!("MIDI output connect failed for {name}: {e}"),
            }
        }
    }

    /// Connects every port not yet connected; drops vanished ones.
    pub fn refresh(&mut self, on_msg: impl Fn(String, Vec<u8>) + Send + Sync + Clone + 'static) -> (Vec<String>, Vec<String>) {
        let available = Self::available_ports();
        let mut removed = Vec::new();
        self.conns.retain(|(n, _)| {
            let keep = available.contains(n);
            if !keep {
                removed.push(n.clone());
            }
            keep
        });
        let mut added = Vec::new();
        for name in available {
            if self.conns.iter().any(|c| c.0 == name) {
                continue;
            }
            let Ok(mi) = midir::MidiInput::new("nexus-dj") else { continue };
            let Some(port) = mi.ports().into_iter().find(|p| mi.port_name(p).ok().as_deref() == Some(name.as_str())) else { continue };
            let cb = on_msg.clone();
            let n2 = name.clone();
            match mi.connect(&port, "nexus-dj-in", move |_ts, bytes, _| cb(n2.clone(), bytes.to_vec()), ()) {
                Ok(c) => {
                    added.push(name.clone());
                    self.conns.push((name, c));
                }
                Err(e) => log::warn!("MIDI connect failed for {name}: {e}"),
            }
        }
        if !added.is_empty() || !removed.is_empty() || self.outs.is_empty() {
            self.refresh_outputs();
        }
        (added, removed)
    }
}

impl Default for MidiManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ddj400_profile_loads() {
        let (name, map) = builtin_for("DDJ-400 MIDI 1").expect("profile");
        assert_eq!(name, "Pioneer DDJ-400");
        assert!(map.len() > 100);
        let play = map.iter().find(|e| e.action == "deck.a.play").unwrap();
        assert_eq!((play.channel, play.data1), (0, 0x0B));
        assert!(builtin_for("Some Other Controller").is_none());
        assert_eq!(builtin_for("PIONEER DDJ-SB3").unwrap().0, "Pioneer DDJ-400");
        assert!(looks_like_ddj(&parse(&[0xB0, 0x21, 0x41]).unwrap()));
        assert!(!looks_like_ddj(&parse(&[0xB5, 0x21, 0x41]).unwrap()));
        assert_eq!(builtin_for("DDJ-FLX4 MIDI 1").unwrap().0, "Pioneer DDJ-FLX4");
    }

    #[test]
    fn pickup_waits_for_the_fader() {
        let mut p = Pickup::default();
        assert_eq!(p.take("deck.a.pitch", 0.5, Some(0.5)), (true, false));
        std::thread::sleep(std::time::Duration::from_millis(450));
        // SYNC moved the software tempo to 0.7: the fader at 0.52 must not jump it.
        assert_eq!(p.take("deck.a.pitch", 0.52, Some(0.7)), (false, true));
        assert_eq!(p.take("deck.a.pitch", 0.6, Some(0.7)), (false, false));
        // Fader crosses the software value → takes over.
        assert_eq!(p.take("deck.a.pitch", 0.72, Some(0.7)), (true, false));
        assert_eq!(builtin_init_sysex("DDJ-400").unwrap().len(), 12);
        assert_eq!(builtin_vu("Pioneer DDJ-400"), vec![(0, 0, 2), (1, 1, 2)]);
    }

    #[test]
    fn parse_messages() {
        let m = parse(&[0x91, 0x0B, 0x7F]).unwrap();
        assert_eq!((m.kind, m.channel, m.data1, m.value), (MsgKind::NoteOn, 1, 11, 127));
        assert_eq!(parse(&[0x90, 0x0B, 0x00]).unwrap().kind, MsgKind::NoteOff);
        assert_eq!(parse(&[0xB0, 0x13, 0x40]).unwrap().kind, MsgKind::Cc);
        let pb = parse(&[0xE0, 0x00, 0x40]).unwrap();
        assert_eq!(pb.value14, 8192);
        assert!(parse(&[0xF8]).is_none());
    }

    #[test]
    fn values() {
        let e = MappingEntry { kind: "cc".into(), channel: 0, data1: 33, action: "deck.a.jog".into(), control: ControlType::RelativeTwos, invert: false, scale: None, msb14: false, led: false };
        let m = parse(&[0xB0, 33, 0x7E]).unwrap();
        assert!(e.matches(&m));
        assert_eq!(value_for(&e, &m), ActionValue::Relative(-2));
        let e2 = MappingEntry { control: ControlType::RelativeOffset, ..e.clone() };
        assert_eq!(value_for(&e2, &parse(&[0xB0, 33, 66]).unwrap()), ActionValue::Relative(2));
        let e3 = MappingEntry { control: ControlType::Absolute, invert: true, ..e.clone() };
        assert_eq!(value_for(&e3, &parse(&[0xB0, 33, 127]).unwrap()), ActionValue::Absolute(0.0));
        let b = MappingEntry { kind: "note".into(), channel: 0, data1: 11, action: "deck.a.play".into(), control: ControlType::Button, invert: false, scale: None, msb14: false, led: false };
        assert_eq!(value_for(&b, &parse(&[0x90, 11, 127]).unwrap()), ActionValue::Pressed(true));
        assert_eq!(value_for(&b, &parse(&[0x80, 11, 0]).unwrap()), ActionValue::Pressed(false));
        assert!(!b.matches(&parse(&[0x91, 11, 127]).unwrap()), "channel must match");
    }
}
