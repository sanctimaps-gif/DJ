//! End-to-end test of the engine *process* through its JSON-lines protocol
//! (exactly what Electron does), using the null audio backend.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

struct Engine { child: Child, stdin: ChildStdin, rx: Receiver<Value>, next: u64, events: Vec<Value>, last_status: Option<Value> }

impl Engine {
    fn start(dir: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nexus-engine"))
            .args(["--data-dir", dir.to_str().unwrap(), "--null-audio", "--no-midi", "--no-volume-watch"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Ok(v) = serde_json::from_str::<Value>(&l) { if tx.send(v).is_err() { break; } }
        });
        let mut e = Engine { child, stdin, rx, next: 1, events: vec![], last_status: None };
        e.wait_event("ready", 10);
        e
    }
    fn pump(&mut self, v: Value) -> Option<Value> {
        if v["type"] == "event" {
            if v["event"] == "status" { self.last_status = Some(v["data"].clone()); } else { self.events.push(v.clone()); }
            None
        } else { Some(v) }
    }
    fn call(&mut self, cmd: &str, args: Value) -> Value {
        let id = self.next; self.next += 1;
        writeln!(self.stdin, "{}", json!({"id": id, "cmd": cmd, "args": args})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let v = self.rx.recv_timeout(deadline - Instant::now()).unwrap_or_else(|_| panic!("timeout waiting for {cmd}"));
            if let Some(r) = self.pump(v) { if r["id"] == id { return r; } }
        }
    }
    fn ok(&mut self, cmd: &str, args: Value) -> Value {
        let r = self.call(cmd, args);
        assert_eq!(r["ok"], true, "{cmd} failed: {r}");
        r["result"].clone()
    }
    fn wait_event(&mut self, name: &str, secs: u64) -> Value {
        if let Some(i) = self.events.iter().position(|e| e["event"] == name) { return self.events.remove(i)["data"].clone(); }
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            match self.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(v) => { if v["type"] == "event" && v["event"] == name { return v["data"].clone(); } self.pump(v); }
                Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => panic!("event {name} not received"),
            }
        }
    }
    fn settle(&mut self, ms: u64) -> Value {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end { if let Ok(v) = self.rx.recv_timeout(Duration::from_millis(20)) { self.pump(v); } }
        self.last_status.clone().expect("status")
    }
}

impl Drop for Engine { fn drop(&mut self) { let _ = writeln!(self.stdin, "{}", json!({"id": 0, "cmd": "engine.shutdown"})); let _ = self.child.wait(); } }

fn fx(n: &str) -> String { format!("{}/../../fixtures/{n}", env!("CARGO_MANIFEST_DIR")) }

#[test]
fn full_session_over_ipc() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path());
    // Validation errors
    assert_eq!(e.call("nope", json!({}))["error"]["code"], "unknown_command");
    assert_eq!(e.call("deck.play", json!({"deck": 7}))["error"]["code"], "bad_request");
    assert_eq!(e.call("mixer.set", json!({"param": "volume", "ch": 0, "value": 9}))["error"]["code"], "bad_request");
    assert_eq!(e.call("library.import", json!({"paths": ["relative/path.mp3"]}))["error"]["code"], "bad_request");

    // Import + analysis
    let rep = e.ok("library.import", json!({"paths": [fx("loop128_am.flac"), fx("loop100_c.wav"), fx("with_cover.mp3")], "analyze": true}));
    assert_eq!(rep["added"], 3);
    let mut done = 0;
    while done < 3 { let d = e.wait_event("analysis.done", 30); assert_eq!(d["ok"], true, "{d}"); done += 1; }
    let page = e.ok("library.query", json!({"sort": [{"column": "bpm", "desc": false}]}));
    let rows = page["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["bpm"], 100.0);
    assert_eq!(rows[0]["camelot"], "8B");
    assert_eq!(rows[2]["camelot"], "8A");
    let id_a = rows[2]["id"].as_i64().unwrap();
    let id_b = rows[0]["id"].as_i64().unwrap();
    let harmonic = e.ok("library.query", json!({"camelot": ["8A", "7A", "9A", "8B"], "bpm_min": 95, "bpm_max": 130}));
    assert_eq!(harmonic["total"], 3);

    // Load both decks, play simultaneously
    e.ok("deck.load", json!({"deck": 0, "track_id": id_a}));
    let la = e.wait_event("deck.loaded", 20);
    assert_eq!(la["track"]["id"], id_a);
    assert!(la["waveform"].as_str().unwrap().len() > 100);
    e.ok("deck.load", json!({"deck": 1, "track_id": id_b}));
    e.wait_event("deck.loaded", 20);
    e.ok("deck.play", json!({"deck": 0, "on": true}));
    e.ok("deck.play", json!({"deck": 1, "on": true}));
    let s = e.settle(800);
    assert_eq!(s["decks"][0]["playing"], true);
    assert_eq!(s["decks"][1]["playing"], true);
    assert!(s["decks"][0]["position"].as_f64().unwrap() > 0.5);
    assert!(s["mixer"]["master_meter"]["peak_l"].as_f64().unwrap() > 0.05, "master meter shows signal");
    assert_eq!(s["decks"][0]["bpm"], 128.0);

    // Sync B to A
    e.ok("deck.sync", json!({"deck": 1}));
    let s = e.settle(300);
    assert!((s["decks"][1]["current_bpm"].as_f64().unwrap() - 128.0).abs() < 0.01);

    // Mixer: crossfader full A → B's channel no longer in master (meter-based)
    e.ok("mixer.set", json!({"param": "crossfader", "value": 0.0}));
    e.ok("mixer.set", json!({"param": "xf_curve", "value": "custom", "custom": 0.4}));
    e.ok("fx.set", json!({"unit": 0, "slot": 0, "kind": "echo", "on": true, "wet": 0.5, "beats": 0.5}));

    // Hot cue: set on A, persisted, restored on reload
    e.ok("deck.seek", json!({"deck": 0, "pos": 4.0}));
    e.settle(100);
    e.ok("deck.hotcue", json!({"deck": 0, "slot": 0, "action": "press"}));
    let hc = e.wait_event("deck.hotcues", 5);
    assert_eq!(hc["hot_cues"].as_array().unwrap().len(), 1);
    e.ok("deck.hotcue_meta", json!({"deck": 0, "slot": 0, "name": "Drop", "color": "#22c55e"}));
    e.ok("deck.auto_loop", json!({"deck": 0, "beats": 4}));
    let s = e.settle(200);
    assert_eq!(s["decks"][0]["loop_active"], true);
    e.ok("deck.loop_save", json!({"deck": 0, "slot": 0, "name": "Loop 4"}));
    e.ok("deck.load", json!({"deck": 0, "track_id": id_a}));
    let la = e.wait_event("deck.loaded", 20);
    assert_eq!(la["hot_cues"][0]["name"], "Drop");
    assert_eq!(la["loops"][0]["name"], "Loop 4");
    let s = e.settle(200);
    assert!(s["decks"][0]["hot_cues"][0].as_f64().is_some());
    // Loading A did not stop B
    assert_eq!(s["decks"][1]["playing"], true);

    // BPM correction keeps the detected value
    let r = e.ok("library.set_bpm", json!({"id": id_b, "bpm": 50.0}));
    assert_eq!(r["analysis"]["bpm_detected"], 100.0);
    assert_eq!(r["analysis"]["bpm_corrected"], 50.0);

    // Playlists
    let p = e.ok("playlist.create", json!({"name": "Set"}))["id"].as_i64().unwrap();
    e.ok("playlist.add", json!({"id": p, "track_ids": [id_a, id_b]}));
    e.ok("playlist.rename", json!({"id": p, "name": "Peak time"}));
    let pls = e.ok("playlist.list", json!({}));
    assert_eq!(pls[0]["name"], "Peak time");
    assert_eq!(pls[0]["track_count"], 2);
    let hist = e.ok("library.query", json!({"source": {"type": "history"}}));
    assert!(hist["total"].as_i64().unwrap() >= 2);

    // MIDI mapping (injected bytes): note 0x0B on ch 1 toggles deck B play.
    e.ok("midi.set_mapping", json!({"mapping": [{"kind": "note", "channel": 0, "data1": 11, "action": "deck.b.play", "control": "button"}]}));
    e.ok("midi.inject", json!({"bytes": [0x90, 11, 127]}));
    let s = e.settle(200);
    assert_eq!(s["decks"][1]["playing"], false, "MIDI play toggled deck B off");

    // Backup / restore
    let bk = dir.path().join("bk.db");
    e.ok("library.backup", json!({"path": bk}));
    e.ok("playlist.delete", json!({"id": p}));
    e.ok("library.restore", json!({"path": bk}));
    assert_eq!(e.ok("playlist.list", json!({})).as_array().unwrap().len(), 1);

    // Browse + settings
    let b = e.ok("library.browse", json!({"path": fx("")}));
    assert!(b["files"].as_array().unwrap().len() >= 10);
    e.ok("settings.set", json!({"key": "ui.theme", "value": "midnight"}));
    assert_eq!(e.ok("settings.get_all", json!({}))["ui.theme"], "midnight");

    // Missing file load error is clean
    let tmp = dir.path().join("gone.wav");
    std::fs::copy(fx("loop100_c.wav"), &tmp).unwrap();
    e.ok("library.import", json!({"paths": [tmp], "analyze": false}));
    std::fs::remove_file(&tmp).unwrap();
    e.ok("deck.load", json!({"deck": 1, "path": tmp}));
    let err = e.wait_event("deck.load_error", 10);
    assert_eq!(err["code"], "missing");
    let s = e.settle(100);
    assert_eq!(s["decks"][1]["loaded"], true, "failed load keeps the previous track");
}

#[test]
fn corrupt_file_reports_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path());
    e.ok("deck.load", json!({"deck": 0, "path": fx("not_audio.mp3")}));
    let err = e.wait_event("deck.load_error", 10);
    assert!(["unsupported", "corrupt"].contains(&err["code"].as_str().unwrap()), "{err}");
}

#[test]
fn record_mix_to_wav_and_new_deck_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path());
    e.ok("deck.load", json!({"deck": 0, "path": fx("loop128_am.flac")}));
    e.wait_event("deck.loaded", 20);
    e.ok("mixer.set", json!({"param": "crossfader", "value": 0.0}));
    e.ok("deck.slip", json!({"deck": 0, "on": true}));
    e.ok("deck.stem", json!({"deck": 0, "stem": "bass", "muted": true}));
    assert_eq!(e.call("deck.stem", json!({"deck": 0, "stem": "piano", "muted": true}))["ok"], false);
    let r = e.ok("engine.record", json!({"on": true}));
    let path = r["path"].as_str().unwrap().to_string();
    e.ok("deck.play", json!({"deck": 0, "on": true}));
    let s = e.settle(1200);
    assert_eq!(s["decks"][0]["slip"], true);
    e.ok("deck.brake", json!({"deck": 0, "seconds": 0.3}));
    e.settle(600);
    let r = e.ok("engine.record", json!({"on": false}));
    assert!(r["seconds"].as_f64().unwrap() > 1.0, "{r}");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
    assert_eq!(data_len + 44, bytes.len());
    let samples: Vec<f32> = bytes[44..].chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    assert!(samples.iter().fold(0.0f32, |a, &b| a.max(b.abs())) > 0.05, "recording contains audio");
    assert_eq!(e.settle(100)["decks"][0]["playing"], false, "brake stopped the deck");
}

#[test]
fn ddj400_profile_drives_the_engine() {
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::start(dir.path());
    let profiles = e.ok("midi.builtin", json!({}));
    let ddj = profiles.as_array().unwrap().iter().find(|p| p["name"] == "Pioneer DDJ-400").unwrap().clone();
    e.ok("midi.set_mapping", json!({"mapping": ddj["mapping"]}));
    e.ok("deck.load", json!({"deck": 0, "path": fx("loop128_am.flac")}));
    e.wait_event("deck.loaded", 20);
    // PLAY/PAUSE deck 1
    e.ok("midi.inject", json!({"bytes": [0x90, 0x0B, 0x7F]}));
    e.ok("midi.inject", json!({"bytes": [0x80, 0x0B, 0x00]}));
    assert_eq!(e.settle(200)["decks"][0]["playing"], true);
    // Tempo fader (14-bit): LSB then MSB, top (127, marked − on the DDJ) = slower (−8 %)
    e.ok("midi.inject", json!({"bytes": [0xB0, 0x20, 0x7F]}));
    e.ok("midi.inject", json!({"bytes": [0xB0, 0x00, 0x7F]}));
    let p = e.settle(150)["decks"][0]["pitch"].as_f64().unwrap();
    assert!((p + 0.08).abs() < 1e-3, "pitch {p}");
    e.ok("midi.inject", json!({"bytes": [0xB0, 0x20, 0x00]}));
    e.ok("midi.inject", json!({"bytes": [0xB0, 0x00, 0x40]}));
    let p = e.settle(150)["decks"][0]["pitch"].as_f64().unwrap();
    assert!(p.abs() < 0.002, "centre {p}");
    // Hot cue pad 1 (HOT CUE mode, deck 1 = channel 8 → 0x97)
    e.ok("midi.inject", json!({"bytes": [0x97, 0x00, 0x7F]}));
    e.ok("midi.inject", json!({"bytes": [0x97, 0x00, 0x00]}));
    assert!(e.settle(200)["decks"][0]["hot_cues"][0].as_f64().is_some());
    // BEAT LOOP pad 4 beats
    e.ok("midi.inject", json!({"bytes": [0x97, 0x64, 0x7F]}));
    assert_eq!(e.settle(150)["decks"][0]["loop_active"], true);
    // Crossfader full left (14-bit on channel 7 → 0xB6)
    e.ok("midi.inject", json!({"bytes": [0xB6, 0x3F, 0x00]}));
    e.ok("midi.inject", json!({"bytes": [0xB6, 0x1F, 0x00]}));
    assert!(e.settle(150)["mixer"]["crossfader"].as_f64().unwrap() < 0.01);
    // Jog: touch + turn backwards scratches
    let before = e.settle(50)["decks"][0]["position"].as_f64().unwrap();
    e.ok("midi.inject", json!({"bytes": [0x90, 0x36, 0x7F]}));
    for _ in 0..40 { e.ok("midi.inject", json!({"bytes": [0xB0, 0x22, 0x30]})); }
    let s = e.settle(400);
    assert_eq!(s["decks"][0]["scratching"], true);
    assert!(s["decks"][0]["position"].as_f64().unwrap() < before, "jog moved backwards");
    e.ok("midi.inject", json!({"bytes": [0x90, 0x36, 0x00]}));
    // LOAD button asks the UI to load the selected track on deck 2
    e.ok("midi.inject", json!({"bytes": [0x96, 0x47, 0x7F]}));
    let a = e.wait_event("midi.action", 5);
    assert_eq!(a["action"], "deck.b.load");
}
