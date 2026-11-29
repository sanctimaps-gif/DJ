//! Request handlers (IPC command → engine command / library job).

use super::Controller;
use crate::audio::{self, AudioConfig};
use crate::midi::{ActionValue, MappingEntry};
use crate::protocol::{Args, PResult, ProtoError, Request};
use crate::rt::{Command, EqBand, HotCueAction, JogMode, XfAssign, NUM_HOT_CUES};
use nexus_dsp::{CrossfaderCurve, EffectKind};
use nexus_library::{SavedLoop, TrackQuery};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn ok() -> Option<PResult<Value>> {
    Some(Ok(json!(true)))
}

fn abs_path(p: &str) -> PResult<PathBuf> {
    let pb = PathBuf::from(p);
    if !pb.is_absolute() {
        return Err(ProtoError::bad("absolute path required"));
    }
    Ok(pb)
}

impl Controller {
    fn remember(&mut self, key: String, r: &Request) {
        if r.id != 0 {
            self.replay.insert(key, (r.cmd.clone(), r.args.clone()));
        }
    }

    /// Returns `None` when the response is sent asynchronously.
    pub(crate) fn handle_request(&mut self, r: Request) -> Option<PResult<Value>> {
        let a = &r.args;
        let id = r.id;
        macro_rules! t {
            ($e:expr) => {
                match $e {
                    Ok(v) => v,
                    Err(e) => return Some(Err(e)),
                }
            };
        }
        macro_rules! lib_async {
            ($f:expr) => {{
                let out = self.out.clone();
                let f = $f;
                self.lib.call(move |l| {
                    let res: anyhow::Result<Value> = f(l);
                    out.reply(id, res.map_err(ProtoError::from));
                });
                return None;
            }};
        }
        match r.cmd.as_str() {
            // ------------------------------------------------------------ engine
            "engine.hello" => Some(Ok(json!({"version": super::VERSION, "protocol": crate::protocol::PROTOCOL_VERSION,
                "sample_rate": self.engine_sr, "audio": self.audio_info}))),
            "engine.shutdown" => {
                self.shutdown = true;
                ok()
            }
            "engine.status" => Some(Ok(self.last_status.as_ref().map(super::status_json).unwrap_or(Value::Null))),

            // ------------------------------------------------------------ audio
            "audio.devices" => Some(Ok(json!({"devices": audio::list_devices(), "hosts": cpal::available_hosts().iter().map(|h| h.name()).collect::<Vec<_>>()}))),
            "audio.status" => Some(Ok(json!({"info": self.audio_info, "config": self.audio_cfg, "fallback": self.audio_fallback}))),
            "audio.configure" => {
                let cfg: AudioConfig = t!(serde_json::from_value(a.clone()).map_err(|e| ProtoError::bad(format!("invalid audio config: {e}"))));
                if let Some(b) = cfg.buffer_size {
                    if !(16..=8192).contains(&b) {
                        return Some(Err(ProtoError::bad("buffer size out of range")));
                    }
                }
                let mut cfg = cfg;
                if self.opts.force_null_audio {
                    cfg.null = true;
                }
                let info = self.open_audio(cfg.clone());
                let v = serde_json::to_value(&cfg).unwrap_or(Value::Null);
                self.lib.call(move |l| {
                    let _ = l.set_setting("audio.config", &v);
                });
                Some(Ok(json!({"info": info, "fallback": self.audio_fallback})))
            }
            "audio.test_tone" => {
                let freq = t!(a.num_in("freq", 0.0, 20_000.0)) as f32;
                let level = t!(a.num_in("level", 0.0, 0.5)) as f32;
                self.send(Command::SetTestTone { freq, level });
                ok()
            }

            // ------------------------------------------------------------ decks
            "deck.load" => {
                let deck = t!(a.deck());
                let tid = t!(a.opt_int("track_id"));
                let path = t!(a.opt_string("path", 4096));
                if tid.is_none() && path.is_none() {
                    return Some(Err(ProtoError::bad("track_id or path required")));
                }
                if let Some(p) = &path {
                    t!(abs_path(p));
                }
                let play = t!(a.opt_bool("play")).unwrap_or(false);
                let start = t!(a.opt_num("start_at"));
                let load_id = self.start_load(deck, tid, path, start, play);
                Some(Ok(json!({"load_id": load_id})))
            }
            "deck.unload" => {
                let deck = t!(a.deck());
                self.decks[deck].cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                self.decks[deck].row = None;
                self.decks[deck].track_id = 0;
                self.send(Command::Unload { deck });
                self.decks[deck].track = None;
                ok()
            }
            "deck.play" => {
                let deck = t!(a.deck());
                match t!(a.opt_bool("on")) {
                    Some(on) => self.send(Command::Play { deck, on }),
                    None => self.send(Command::TogglePlay { deck }),
                }
                ok()
            }
            "deck.cue" => {
                let deck = t!(a.deck());
                let pressed = t!(a.boolean("pressed"));
                self.send(Command::Cue { deck, pressed });
                ok()
            }
            "deck.set_cue" => {
                let deck = t!(a.deck());
                let pos = t!(a.opt_num("pos"));
                self.send(Command::SetCuePoint { deck, pos });
                ok()
            }
            "deck.seek" => {
                let deck = t!(a.deck());
                let pos = t!(a.num_in("pos", 0.0, 1e6));
                self.send(Command::Seek { deck, pos });
                ok()
            }
            "deck.seek_relative" => {
                let deck = t!(a.deck());
                let delta = t!(a.num_in("delta", -1e5, 1e5));
                self.send(Command::SeekRelative { deck, delta });
                ok()
            }
            "deck.pitch" => {
                let deck = t!(a.deck());
                let pitch = t!(a.num_in("pitch", -0.5, 1.0));
                self.send(Command::SetPitch { deck, pitch });
                self.remember(format!("pitch{deck}"), &r);
                ok()
            }
            "deck.pitch_range" => {
                let deck = t!(a.deck());
                let range = t!(a.num_in("range", 0.02, 1.0));
                self.send(Command::SetPitchRange { deck, range });
                self.remember(format!("prange{deck}"), &r);
                ok()
            }
            "deck.bend" => {
                let deck = t!(a.deck());
                let amount = t!(a.num_in("amount", -1.0, 1.0));
                self.send(Command::PitchBend { deck, amount });
                ok()
            }
            "deck.keylock" => {
                let deck = t!(a.deck());
                let on = t!(a.boolean("on"));
                self.send(Command::SetKeylock { deck, on });
                self.remember(format!("keylock{deck}"), &r);
                ok()
            }
            "deck.key_shift" => {
                let deck = t!(a.deck());
                let s = t!(a.num_in("semitones", -12.0, 12.0));
                self.send(Command::SetKeyShift { deck, semitones: s });
                self.remember(format!("keyshift{deck}"), &r);
                ok()
            }
            "deck.jog_touch" => {
                let deck = t!(a.deck());
                let touched = t!(a.boolean("touched"));
                self.send(Command::JogTouch { deck, touched });
                ok()
            }
            "deck.jog" => {
                let deck = t!(a.deck());
                let revs = t!(a.num_in("revolutions", -20.0, 20.0));
                self.send(Command::JogMove { deck, revolutions: revs });
                ok()
            }
            "deck.jog_search" => {
                let deck = t!(a.deck());
                let revs = t!(a.num_in("revolutions", -50.0, 50.0));
                self.send(Command::JogSearch { deck, revolutions: revs });
                ok()
            }
            "deck.jog_mode" => {
                let deck = t!(a.deck());
                let mode = match t!(a.string("mode", 16)).as_str() {
                    "vinyl" => JogMode::Vinyl,
                    "cdj" => JogMode::Cdj,
                    _ => return Some(Err(ProtoError::bad("mode must be vinyl or cdj"))),
                };
                self.send(Command::SetJogMode { deck, mode });
                self.remember(format!("jogmode{deck}"), &r);
                ok()
            }
            "deck.sync" => {
                let deck = t!(a.deck());
                self.send(Command::Sync { deck });
                ok()
            }
            "deck.sync_lock" => {
                let deck = t!(a.deck());
                let on = t!(a.boolean("on"));
                self.send(Command::SetSyncLock { deck, on });
                ok()
            }
            "deck.quantize" => {
                let deck = t!(a.deck());
                let on = t!(a.boolean("on"));
                self.send(Command::SetQuantize { deck, on });
                self.remember(format!("quantize{deck}"), &r);
                ok()
            }
            "deck.hotcue" => {
                let deck = t!(a.deck());
                let slot = t!(a.int("slot"));
                if !(0..NUM_HOT_CUES as i64).contains(&slot) {
                    return Some(Err(ProtoError::bad("slot out of range")));
                }
                let action = match t!(a.string("action", 16)).as_str() {
                    "press" => HotCueAction::Press,
                    "release" => HotCueAction::Release,
                    "delete" => HotCueAction::Delete,
                    "set" => HotCueAction::Set(t!(a.num_in("pos", 0.0, 1e6))),
                    _ => return Some(Err(ProtoError::bad("invalid action"))),
                };
                self.send(Command::HotCue { deck, slot: slot as usize, action });
                ok()
            }
            "deck.hotcue_meta" => {
                let deck = t!(a.deck());
                let slot = t!(a.int("slot"));
                let color = t!(a.opt_string("color", 7));
                let name = t!(a.opt_string("name", 64));
                let tid = self.decks[deck].track_id;
                let Some(cue) = self.decks[deck].hot_cues.iter_mut().find(|c| c.slot == slot) else {
                    return Some(Err(ProtoError::new("not_found", "hot cue not set")));
                };
                if let Some(c) = color {
                    cue.color = c;
                }
                if let Some(n) = name {
                    cue.name = n;
                }
                let cue = cue.clone();
                let res = self.lib.wait(move |l| l.set_hot_cue(tid, &cue));
                if let Ok(Err(e)) = res {
                    return Some(Err(e.into()));
                }
                self.emit_hot_cues(deck);
                ok()
            }
            "deck.loop_in" | "deck.loop_out" | "deck.loop_toggle" | "deck.loop_off" => {
                let deck = t!(a.deck());
                self.send(match r.cmd.as_str() {
                    "deck.loop_in" => Command::LoopIn { deck },
                    "deck.loop_out" => Command::LoopOut { deck },
                    "deck.loop_toggle" => Command::LoopToggle { deck },
                    _ => Command::LoopOff { deck },
                });
                ok()
            }
            "deck.auto_loop" => {
                let deck = t!(a.deck());
                let beats = t!(a.num_in("beats", 1.0 / 32.0, 128.0));
                self.send(Command::AutoLoop { deck, beats });
                ok()
            }
            "deck.loop_scale" => {
                let deck = t!(a.deck());
                let f = t!(a.num_in("factor", 0.03, 32.0));
                self.send(Command::LoopScale { deck, factor: f });
                ok()
            }
            "deck.loop_set" => {
                let deck = t!(a.deck());
                let start = t!(a.num_in("start", 0.0, 1e6));
                let end = t!(a.num_in("end", 0.0, 1e6));
                let active = t!(a.opt_bool("active")).unwrap_or(true);
                if end <= start {
                    return Some(Err(ProtoError::bad("end must be after start")));
                }
                self.send(Command::SetLoop { deck, start, end, active });
                ok()
            }
            "deck.loop_save" => {
                let deck = t!(a.deck());
                let slot = t!(a.opt_int("slot")).unwrap_or(0);
                let name = t!(a.opt_string("name", 64)).unwrap_or_default();
                let Some(s) = self.last_status.as_ref().map(|s| s.decks[deck]) else { return Some(Err(ProtoError::new("not_ready", "no status"))) };
                if s.loop_end <= s.loop_start {
                    return Some(Err(ProtoError::new("no_loop", "no loop defined")));
                }
                let tid = self.decks[deck].track_id;
                let lp = SavedLoop { slot, start: s.loop_start, end: s.loop_end, name, color: String::new() };
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_loop(tid, &lp)?;
                    Ok(json!({"loops": l.loops(tid)?}))
                })
            }
            "deck.loop_delete" => {
                let deck = t!(a.deck());
                let slot = t!(a.int("slot"));
                let tid = self.decks[deck].track_id;
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.delete_loop(tid, slot)?;
                    Ok(json!({"loops": l.loops(tid)?}))
                })
            }
            "deck.slip" => {
                let deck = t!(a.deck());
                let on = t!(a.boolean("on"));
                self.send(Command::SetSlip { deck, on });
                self.remember(format!("slip{deck}"), &r);
                ok()
            }
            "deck.brake" => {
                let deck = t!(a.deck());
                let seconds = t!(a.opt_num("seconds")).unwrap_or(1.0).clamp(0.05, 10.0);
                self.send(Command::Brake { deck, seconds });
                ok()
            }
            "deck.stem" => {
                let deck = t!(a.deck());
                let stem = match t!(a.string("stem", 8)).as_str() {
                    "vocal" => 0,
                    "inst" => 1,
                    "bass" => 2,
                    "drums" => 3,
                    _ => return Some(Err(ProtoError::bad("stem must be vocal, inst, bass or drums"))),
                };
                let muted = t!(a.boolean("muted"));
                self.send(Command::SetStemMute { ch: deck, stem, muted });
                self.remember(format!("stem{deck}.{stem}"), &r);
                ok()
            }
            "engine.record" => {
                let on = t!(a.boolean("on"));
                Some(self.set_recording(on))
            }
            "deck.beat_jump" => {
                let deck = t!(a.deck());
                let beats = t!(a.num_in("beats", -512.0, 512.0));
                self.send(Command::BeatJump { deck, beats });
                ok()
            }
            "deck.grid" => {
                // Manual BPM / beat-grid correction (persisted, original kept).
                let deck = t!(a.deck());
                let s = self.last_status.as_ref().map(|s| s.decks[deck]);
                let bpm = t!(a.opt_num("bpm")).or(s.map(|s| s.bpm)).unwrap_or(0.0);
                let fb = t!(a.opt_num("first_beat")).or(s.map(|s| s.first_beat)).unwrap_or(0.0);
                if !(0.0..=400.0).contains(&bpm) {
                    return Some(Err(ProtoError::bad("bpm out of range")));
                }
                self.send(Command::SetBeatGrid { deck, bpm, first_beat: fb });
                let tid = self.decks[deck].track_id;
                let set_bpm = a.get("bpm").is_some();
                let set_fb = a.get("first_beat").is_some();
                if tid > 0 {
                    lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                        if set_bpm && bpm > 0.0 {
                            l.set_bpm(tid, Some(bpm))?;
                        }
                        if set_fb {
                            l.set_grid(tid, Some(fb))?;
                        }
                        Ok(json!({"track": l.track(tid)?, "analysis": l.get_analysis(tid)?}))
                    })
                }
                ok()
            }

            // ------------------------------------------------------------ mixer
            "mixer.set" => {
                let param = t!(a.string("param", 32));
                let ch = a.get("ch").and_then(|v| v.as_u64()).map(|v| v as usize);
                let needs_ch = !matches!(param.as_str(), "crossfader" | "xf_curve" | "master" | "cue_mix" | "headphone" | "split_cue" | "limiter");
                let ch = if needs_ch {
                    match ch {
                        Some(c) if c < crate::rt::NUM_DECKS => c,
                        _ => return Some(Err(ProtoError::bad("ch required (0 or 1)"))),
                    }
                } else {
                    0
                };
                let num = |lo: f64, hi: f64| -> PResult<f32> { a.num_in("value", lo, hi).map(|v| v as f32) };
                let cmd = match param.as_str() {
                    "gain" => Command::SetGain { ch, gain: t!(num(0.0, 4.0)) },
                    "eq_low" => Command::SetEq { ch, band: EqBand::Low, gain: t!(num(0.0, 2.0)) },
                    "eq_mid" => Command::SetEq { ch, band: EqBand::Mid, gain: t!(num(0.0, 2.0)) },
                    "eq_high" => Command::SetEq { ch, band: EqBand::High, gain: t!(num(0.0, 2.0)) },
                    "filter" => Command::SetFilter { ch, value: t!(num(-1.0, 1.0)) },
                    "filter_res" => Command::SetFilterResonance { ch, value: t!(num(0.0, 1.0)) },
                    "volume" => Command::SetVolume { ch, value: t!(num(0.0, 1.0)) },
                    "pfl" => Command::SetPfl { ch, on: t!(a.boolean("value")) },
                    "xf_assign" => Command::SetXfAssign {
                        ch,
                        assign: match t!(a.string("value", 8)).as_str() {
                            "a" | "A" => XfAssign::A,
                            "b" | "B" => XfAssign::B,
                            "thru" => XfAssign::Thru,
                            _ => return Some(Err(ProtoError::bad("value must be a, b or thru"))),
                        },
                    },
                    "crossfader" => Command::SetCrossfader { value: t!(num(0.0, 1.0)) },
                    "xf_curve" => {
                        let curve = match t!(a.string("value", 16)).as_str() {
                            "smooth" => CrossfaderCurve::Smooth,
                            "sharp" => CrossfaderCurve::Sharp,
                            "custom" => CrossfaderCurve::Custom(t!(a.num_in("custom", 0.0, 1.0)) as f32),
                            _ => return Some(Err(ProtoError::bad("curve must be smooth, sharp or custom"))),
                        };
                        Command::SetCrossfaderCurve { curve, reverse: t!(a.opt_bool("reverse")).unwrap_or(false) }
                    }
                    "master" => Command::SetMaster { value: t!(num(0.0, 1.0)) },
                    "cue_mix" => Command::SetCueMix { value: t!(num(0.0, 1.0)) },
                    "headphone" => Command::SetHeadphone { value: t!(num(0.0, 1.0)) },
                    "split_cue" => Command::SetSplitCue { on: t!(a.boolean("value")) },
                    "limiter" => Command::SetLimiter { on: t!(a.boolean("value")) },
                    _ => return Some(Err(ProtoError::bad(format!("unknown mixer param {param}")))),
                };
                self.send(cmd);
                self.remember(format!("mixer.{param}.{ch}"), &r);
                ok()
            }
            "fx.set" => {
                let unit = t!(a.int("unit")) as usize;
                let slot = t!(a.int("slot")) as usize;
                if unit >= crate::rt::NUM_DECKS || slot >= crate::rt::FX_SLOTS {
                    return Some(Err(ProtoError::bad("unit/slot out of range")));
                }
                let st = &mut self.fx_state[unit][slot];
                if let Some(k) = t!(a.opt_string("kind", 16)) {
                    st.kind = t!(EffectKind::from_name(&k).ok_or_else(|| ProtoError::bad("unknown effect")));
                }
                if let Some(on) = t!(a.opt_bool("on")) {
                    st.on = on;
                }
                for (k, slot_v) in [("wet", &mut st.params.wet), ("p1", &mut st.params.p1), ("p2", &mut st.params.p2)] {
                    if let Some(v) = t!(a.opt_num(k)) {
                        *slot_v = v.clamp(0.0, 1.0) as f32;
                    }
                }
                if let Some(b) = t!(a.opt_num("beats")) {
                    st.params.beats = b.clamp(1.0 / 32.0, 32.0) as f32;
                }
                if let Some(s) = t!(a.opt_bool("bpm_sync")) {
                    st.params.bpm_sync = s;
                }
                let st = *st;
                self.send(Command::SetFxKind { unit, slot, kind: st.kind });
                self.send(Command::SetFxParams { unit, slot, params: st.params });
                self.send(Command::SetFxEnabled { unit, slot, on: st.on });
                let full = json!({"unit": unit, "slot": slot, "kind": st.kind.name(), "on": st.on, "wet": st.params.wet,
                    "p1": st.params.p1, "p2": st.params.p2, "beats": st.params.beats, "bpm_sync": st.params.bpm_sync});
                self.replay.insert(format!("fx.{unit}.{slot}"), ("fx.set".into(), full.clone()));
                Some(Ok(full))
            }
            "fx.list" => Some(Ok(json!(EffectKind::ALL.iter().map(|k| k.name()).collect::<Vec<_>>()))),

            // ------------------------------------------------------------ library
            "library.query" => {
                let q: TrackQuery = t!(serde_json::from_value(a.clone()).map_err(|e| ProtoError::bad(format!("invalid query: {e}"))));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(serde_json::to_value(l.query_tracks(&q)?)?) })
            }
            "library.track" => {
                let tid = t!(a.int("id"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    Ok(json!({"track": l.track(tid)?, "analysis": l.get_analysis(tid)?, "hot_cues": l.hot_cues(tid)?, "loops": l.loops(tid)?}))
                })
            }
            "library.stats" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(serde_json::to_value(l.stats()?)?) }),
            "library.distinct" => {
                let f = t!(a.string("field", 16));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!(l.distinct_values(&f)?)) })
            }
            "library.import" | "library.add_folder" | "library.refresh" => {
                let paths: Vec<PathBuf> = if r.cmd == "library.refresh" {
                    vec![]
                } else if r.cmd == "library.add_folder" {
                    vec![t!(abs_path(&t!(a.string("path", 4096))))]
                } else {
                    let v = t!(a.strings("paths", 10_000, 4096));
                    t!(v.iter().map(|p| abs_path(p)).collect::<PResult<Vec<_>>>())
                };
                let is_folder = r.cmd == "library.add_folder";
                let refresh = r.cmd == "library.refresh";
                let out = self.out.clone();
                let analysis = self.analysis.clone();
                let auto = t!(a.opt_bool("analyze")).unwrap_or(true);
                self.lib.call(move |l| {
                    if is_folder {
                        let _ = l.add_music_folder(&paths[0]);
                    }
                    let cancel = AtomicBool::new(false);
                    let o2 = out.clone();
                    let mut prog = move |p: nexus_library::ScanProgress| o2.event("library.scan_progress", json!(p));
                    // Copy files from USB keys / external drives into the app (default on).
                    let copy = match l.get_setting("library.copy_removable").ok().flatten().and_then(|v| v.as_bool()) {
                        Some(false) => nexus_library::CopyMode::Never,
                        _ => nexus_library::CopyMode::Removable,
                    };
                    let res = if refresh {
                        l.refresh(&mut prog, &cancel)
                    } else {
                        let vols = nexus_library::volumes::list_volumes();
                        l.import_paths_with(&paths, &vols, copy, &mut prog, &cancel)
                    };
                    match res {
                        Ok(rep) => {
                            if auto {
                                let pending = l.pending_analysis(100_000).unwrap_or_default();
                                analysis.enqueue(&pending);
                            }
                            out.event("library.changed", json!({"reason": "import"}));
                            out.ok(id, serde_json::to_value(&rep).unwrap_or(Value::Null));
                        }
                        Err(e) => out.err(id, &ProtoError::from(e)),
                    }
                });
                None
            }
            "library.folders" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!(l.music_folders()?)) }),
            "library.remove_folder" => {
                let p = t!(a.string("path", 4096));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.remove_music_folder(&p)?;
                    Ok(json!(true))
                })
            }
            "library.analyze" => {
                let ids = a.get("ids").map(|_| a.ids("ids")).transpose();
                let ids = t!(ids);
                let force = t!(a.opt_bool("force")).unwrap_or(false);
                let q = self.analysis.clone();
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    let list = match ids {
                        Some(v) if force => v,
                        Some(v) => {
                            let pend: std::collections::HashSet<i64> = l.pending_analysis(1_000_000)?.into_iter().collect();
                            v.into_iter().filter(|i| pend.contains(i)).collect()
                        }
                        None => l.pending_analysis(1_000_000)?,
                    };
                    Ok(json!({"queued": q.enqueue(&list), "pending": q.pending()}))
                })
            }
            "library.analysis_status" => Some(Ok(json!({"pending": self.analysis.pending()}))),
            "library.favorite" => {
                let ids = t!(a.ids("ids"));
                let on = t!(a.boolean("on"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_favorite(&ids, on)?;
                    Ok(json!(true))
                })
            }
            "library.rating" => {
                let tid = t!(a.int("id"));
                let rating = t!(a.int("rating"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_rating(tid, rating)?;
                    Ok(json!(true))
                })
            }
            "library.set_bpm" => {
                let tid = t!(a.int("id"));
                let bpm = t!(a.opt_num("bpm"));
                // Apply immediately to a loaded deck.
                for d in 0..crate::rt::NUM_DECKS {
                    if self.decks[d].track_id == tid {
                        let s = self.last_status.as_ref().map(|s| s.decks[d]);
                        let fb = s.map(|s| s.first_beat).unwrap_or(0.0);
                        if let Some(b) = bpm {
                            self.send(Command::SetBeatGrid { deck: d, bpm: b, first_beat: fb });
                        }
                    }
                }
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_bpm(tid, bpm)?;
                    Ok(json!({"track": l.track(tid)?, "analysis": l.get_analysis(tid)?}))
                })
            }
            "library.set_key" => {
                let tid = t!(a.int("id"));
                let key = t!(a.opt_string("key", 16));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_key(tid, key.as_deref())?;
                    Ok(json!({"track": l.track(tid)?, "analysis": l.get_analysis(tid)?}))
                })
            }
            "library.update" => {
                let tid = t!(a.int("id"));
                let f = |k: &str| a.opt_string(k, 512);
                let (ti, ar, al, ge, co) = (t!(f("title")), t!(f("artist")), t!(f("album")), t!(f("genre")), t!(f("comment")));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.update_track_info(tid, ti.as_deref(), ar.as_deref(), al.as_deref(), ge.as_deref(), co.as_deref())?;
                    Ok(json!({"track": l.track(tid)?}))
                })
            }
            "library.remove" => {
                let ids = t!(a.ids("ids"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"removed": l.remove_tracks(&ids)?})) })
            }
            "library.copy_to_app" => {
                let ids = t!(a.ids("ids"));
                let out = self.out.clone();
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    let vols = nexus_library::volumes::list_volumes();
                    let (mut copied, mut errors) = (0, Vec::new());
                    for (i, id) in ids.iter().enumerate() {
                        match l.copy_track_into_app_on(*id, &vols) {
                            Ok(_) => copied += 1,
                            Err(e) => errors.push(format!("#{id}: {e}")),
                        }
                        out.event("library.scan_progress", json!({"done": i + 1, "total": ids.len(), "current": ""}));
                    }
                    out.event("library.changed", json!({"reason": "copy"}));
                    Ok(json!({"copied": copied, "errors": errors, "music_dir": l.music_dir()}))
                })
            }
            "library.music_dir" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!(l.music_dir())) }),
            "library.check_missing" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                let (m, r) = l.check_missing()?;
                Ok(json!({"missing": m, "restored": r}))
            }),
            "library.relocate" => {
                let root = t!(abs_path(&t!(a.string("root", 4096))));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"relocated": l.relocate_missing(&root, &AtomicBool::new(false))?})) })
            }
            "library.backup" => {
                let p = t!(abs_path(&t!(a.string("path", 4096))));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.backup_to(&p)?;
                    Ok(json!({"path": p}))
                })
            }
            "library.restore" => {
                let p = t!(abs_path(&t!(a.string("path", 4096))));
                let out = self.out.clone();
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.restore_from(&p)?;
                    out.event("library.changed", json!({"reason": "restore"}));
                    Ok(serde_json::to_value(l.stats()?)?)
                })
            }
            "library.clear_cache" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"freed_bytes": l.clear_cache()?})) }),
            "library.history_clear" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                l.clear_history()?;
                Ok(json!(true))
            }),
            "library.browse" => {
                let p = t!(abs_path(&t!(a.string("path", 4096))));
                Some(browse(&p))
            }
            "library.artwork_path" => {
                let h = t!(a.string("hash", 64));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!(l.artwork_path(&h))) })
            }

            // ------------------------------------------------------------ playlists
            "playlist.list" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(serde_json::to_value(l.playlists()?)?) }),
            "playlist.create" => {
                let name = t!(a.string("name", 240));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"id": l.create_playlist(&name, None)?})) })
            }
            "playlist.rename" => {
                let pid = t!(a.int("id"));
                let name = t!(a.string("name", 240));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.rename_playlist(pid, &name)?;
                    Ok(json!(true))
                })
            }
            "playlist.delete" => {
                let pid = t!(a.int("id"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.delete_playlist(pid)?;
                    Ok(json!(true))
                })
            }
            "playlist.add" => {
                let pid = t!(a.int("id"));
                let ids = t!(a.ids("track_ids"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"added": l.add_to_playlist(pid, &ids)?})) })
            }
            "playlist.remove" => {
                let pid = t!(a.int("id"));
                let ids = t!(a.ids("entry_ids"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.remove_from_playlist(pid, &ids)?;
                    Ok(json!(true))
                })
            }
            "playlist.reorder" => {
                let pid = t!(a.int("id"));
                let ids = t!(a.ids("entry_ids"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.reorder_playlist(pid, &ids)?;
                    Ok(json!(true))
                })
            }

            // ------------------------------------------------------------ volumes
            "volumes.list" => Some(Ok(json!(nexus_library::volumes::list_volumes()))),
            "volumes.eject" => {
                let mount = t!(a.string("mount", 4096));
                // Tracks are decoded in RAM: ejecting doesn't stop playback.
                std::thread::spawn({
                    let out = self.out.clone();
                    move || {
                        let r = nexus_library::volumes::eject(&mount).map(|_| json!({"ejected": mount})).map_err(ProtoError::from);
                        out.reply(id, r);
                    }
                });
                None
            }
            "volumes.tag" => {
                let mount = t!(abs_path(&t!(a.string("mount", 4096))));
                Some(nexus_library::volumes::tag_volume(&mount).map(|k| json!({"key": k})).map_err(|e| ProtoError::new("io", e.to_string())))
            }

            // ------------------------------------------------------------ settings
            "settings.get_all" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(Value::Object(l.all_settings()?)) }),
            "settings.set" => {
                let key = t!(a.string("key", 128));
                let value = a.get("value").cloned().unwrap_or(Value::Null);
                if value.to_string().len() > 256 * 1024 {
                    return Some(Err(ProtoError::bad("value too large")));
                }
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_setting(&key, &value)?;
                    Ok(json!(true))
                })
            }

            // ------------------------------------------------------------ MIDI
            "midi.devices" => Some(Ok(json!({"available": crate::midi::MidiManager::available_ports(),
                "connected": self.midi.as_ref().map(|m| m.connected()).unwrap_or_default(), "enabled": self.midi.is_some()}))),
            "midi.actions" => Some(Ok(json!(crate::midi::action_names()))),
            "midi.learn" => {
                self.midi_learn = t!(a.boolean("on"));
                ok()
            }
            "midi.set_mapping" => {
                let map: Vec<MappingEntry> = t!(serde_json::from_value(a.get("mapping").cloned().unwrap_or(Value::Null)).map_err(|e| ProtoError::bad(format!("invalid mapping: {e}"))));
                if map.len() > 2048 {
                    return Some(Err(ProtoError::bad("mapping too large")));
                }
                self.midi_map = map.clone();
                self.midi_profile.clear();
                let v = serde_json::to_value(&map).unwrap_or(Value::Null);
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_setting("midi.mapping", &v)?;
                    Ok(json!({"entries": v.as_array().map(|a| a.len()).unwrap_or(0)}))
                })
            }
            "midi.get_mapping" => Some(Ok(serde_json::to_value(&self.midi_map).unwrap_or(Value::Null))),
            "midi.test_lights" => Some(Ok(json!({"outputs": self.test_lights()}))),
            "midi.monitor" => {
                self.midi_monitor = t!(a.boolean("on"));
                ok()
            }
            "midi.use_builtin" => {
                let ports = self.midi.as_ref().map(|m| m.connected()).unwrap_or_default();
                let found = ports.iter().find_map(|p| crate::midi::builtin_for(p).map(|b| (p.clone(), b)));
                let (port, (name, map)) = found.unwrap_or_else(|| (ports.first().cloned().unwrap_or_default(), crate::midi::default_builtin()));
                self.midi_map = map;
                self.midi_profile = name.clone();
                self.leds.clear();
                self.out.event("midi.profile", json!({"name": name, "port": port}));
                let res = json!({"name": name, "entries": self.midi_map.len()});
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.set_setting("midi.mapping", &json!([]))?;
                    Ok(res)
                })
            }
            "midi.profile_name" => Some(Ok(json!(self.midi_profile))),
            "midi.options" => {
                let o = &mut self.midi_opts;
                if let Some(x) = a.get("bend").and_then(Value::as_f64) {
                    o.bend = x.clamp(0.1, 10.0);
                }
                if let Some(x) = a.get("scratch").and_then(Value::as_f64) {
                    o.scratch = x.clamp(0.1, 5.0);
                }
                if let Some(x) = a.get("browse").and_then(Value::as_f64) {
                    o.browse = x.clamp(1.0, 10.0);
                }
                if let Some(x) = a.get("pickup").and_then(Value::as_bool) {
                    o.pickup = x;
                }
                Some(Ok(json!({"bend": o.bend, "scratch": o.scratch, "browse": o.browse, "pickup": o.pickup})))
            }
            "midi.builtin" => Some(Ok(json!(crate::midi::BUILTIN_PROFILES.iter().filter_map(|p| serde_json::from_str::<Value>(p).ok()).collect::<Vec<_>>()))),
            "midi.profiles" => lib_async!(|l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(serde_json::to_value(l.midi_profiles()?)?) }),
            "midi.save_profile" => {
                let name = t!(a.string("name", 120));
                let dm = t!(a.opt_string("device_match", 240)).unwrap_or_default();
                let mapping = a.get("mapping").cloned().unwrap_or(json!([]));
                let _: Vec<MappingEntry> = t!(serde_json::from_value(mapping.clone()).map_err(|e| ProtoError::bad(format!("invalid mapping: {e}"))));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> { Ok(json!({"id": l.save_midi_profile(&name, &dm, &mapping)?})) })
            }
            "midi.delete_profile" => {
                let pid = t!(a.int("id"));
                lib_async!(move |l: &mut nexus_library::Library| -> anyhow::Result<Value> {
                    l.delete_midi_profile(pid)?;
                    Ok(json!(true))
                })
            }
            "midi.inject" => {
                // Diagnostics / tests: feed raw bytes as if from a controller.
                let bytes: Vec<u8> = t!(a.ids("bytes")).into_iter().map(|b| b.clamp(0, 255) as u8).collect();
                self.on_midi("inject", &bytes);
                ok()
            }

            other => Some(Err(ProtoError::new("unknown_command", format!("unknown command: {other}")))),
        }
    }
}

fn browse(p: &std::path::Path) -> PResult<Value> {
    let rd = std::fs::read_dir(p).map_err(|e| ProtoError::new("io", e.to_string()))?;
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for e in rd.flatten().take(20_000) {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name.starts_with("$") {
            continue;
        }
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            dirs.push(json!({"name": name, "path": path}));
        } else if ft.is_file() && nexus_media::is_supported_path(&path) {
            files.push(json!({"name": name, "path": path, "size": e.metadata().map(|m| m.len()).unwrap_or(0)}));
        }
    }
    let key = |v: &Value| v["name"].as_str().unwrap_or("").to_lowercase();
    dirs.sort_by_key(key);
    files.sort_by_key(key);
    Ok(json!({"path": p, "parent": p.parent(), "dirs": dirs, "files": files}))
}

/// Executes a mapped MIDI action.
pub(crate) fn midi_action(c: &mut Controller, action: &str, v: ActionValue, scale: f64) {
    let parts: Vec<&str> = action.split('.').collect();
    let pressed = matches!(v, ActionValue::Pressed(true));
    let absf = |v: ActionValue| match v {
        ActionValue::Absolute(x) => Some(x),
        _ => None,
    };
    let rel = |v: ActionValue| match v {
        ActionValue::Relative(x) => Some(x),
        ActionValue::Pressed(true) => Some(1),
        _ => None,
    };
    let st = c.last_status;
    match parts.as_slice() {
        ["deck", d, rest @ ..] => {
            let deck = if d.eq_ignore_ascii_case("a") { 0 } else { 1 };
            let ds = st.map(|s| s.decks[deck]);
            match rest {
                ["play"] if pressed => c.send(Command::TogglePlay { deck }),
                ["cue"] => {
                    if let ActionValue::Pressed(p) = v {
                        c.send(Command::Cue { deck, pressed: p })
                    }
                }
                ["sync"] if pressed => c.send(Command::Sync { deck }),
                ["sync_lock"] if pressed => c.send(Command::SetSyncLock { deck, on: !ds.map(|s| s.sync_lock).unwrap_or(false) }),
                ["keylock"] if pressed => c.send(Command::SetKeylock { deck, on: !ds.map(|s| s.keylock).unwrap_or(false) }),
                ["pfl"] if pressed => {
                    let on = !st.map(|s| s.mixer.pfl[deck]).unwrap_or(false);
                    c.out.event("midi.control", json!({"action": action, "value": if on { 1.0 } else { 0.0 }}));
                    c.send(Command::SetPfl { ch: deck, on })
                }
                ["jog"] => {
                    if let Some(r) = rel(v) {
                        let mult = if c.jog_touched[deck] { c.midi_opts.scratch } else { c.midi_opts.bend };
                        c.send(Command::JogMove { deck, revolutions: r as f64 * scale * mult })
                    }
                }
                ["jog_search"] => {
                    if let Some(r) = rel(v) {
                        c.send(Command::JogSearch { deck, revolutions: r as f64 * scale })
                    }
                }
                ["jog_touch"] => {
                    if let ActionValue::Pressed(p) = v {
                        c.jog_touched[deck] = p;
                        c.send(Command::JogTouch { deck, touched: p })
                    }
                }
                ["pitch"] => {
                    if let Some(x) = absf(v) {
                        let range = ds.map(|s| s.pitch_range).unwrap_or(0.08);
                        // Pickup: after SYNC (or a mouse move) the fader must reach the current tempo first.
                        let sw = ds.filter(|s| s.loaded && range > 0.0).map(|s| ((1.0 - s.pitch / range) / 2.0) as f32);
                        let (apply, engaged) = if c.midi_opts.pickup { c.pickup.take(action, x, sw) } else { (true, false) };
                        if engaged {
                            c.out.event("midi.pickup", json!({"action": action, "target": sw, "value": x}));
                        }
                        if !apply {
                            return;
                        }
                        // Fader up = slower (Technics convention): 0 → +range.
                        c.send(Command::SetPitch { deck, pitch: (1.0 - 2.0 * x as f64) * range })
                    }
                }
                ["bend_up"] => c.send(Command::PitchBend { deck, amount: if pressed { 1.0 } else { 0.0 } }),
                ["bend_down"] => c.send(Command::PitchBend { deck, amount: if pressed { -1.0 } else { 0.0 } }),
                ["eq_high"] | ["eq_mid"] | ["eq_low"] => {
                    if let Some(x) = absf(v) {
                        let band = match rest[0] {
                            "eq_high" => EqBand::High,
                            "eq_mid" => EqBand::Mid,
                            _ => EqBand::Low,
                        };
                        c.send(Command::SetEq { ch: deck, band, gain: knob_to_eq(x) })
                    }
                }
                ["gain"] => {
                    if let Some(x) = absf(v) {
                        c.send(Command::SetGain { ch: deck, gain: knob_to_eq(x) })
                    }
                }
                ["filter"] => {
                    if let Some(x) = absf(v) {
                        c.send(Command::SetFilter { ch: deck, value: x * 2.0 - 1.0 })
                    }
                }
                ["volume"] => {
                    if let Some(x) = absf(v) {
                        c.send(Command::SetVolume { ch: deck, value: x })
                    }
                }
                ["loop_in"] if pressed => c.send(Command::LoopIn { deck }),
                ["loop_out"] if pressed => c.send(Command::LoopOut { deck }),
                ["loop_toggle"] if pressed => c.send(Command::LoopToggle { deck }),
                ["loop_halve"] if pressed => c.send(Command::LoopScale { deck, factor: 0.5 }),
                ["loop_double"] if pressed => c.send(Command::LoopScale { deck, factor: 2.0 }),
                ["auto_loop_4"] if pressed => c.send(Command::AutoLoop { deck, beats: 4.0 }),
                ["auto_loop_8"] if pressed => c.send(Command::AutoLoop { deck, beats: 8.0 }),
                ["beatjump_back"] if pressed => c.send(Command::BeatJump { deck, beats: -4.0 }),
                ["beatjump_fwd"] if pressed => c.send(Command::BeatJump { deck, beats: 4.0 }),
                ["hotcue", n] => {
                    if let Ok(i) = n.parse::<usize>() {
                        if (1..=NUM_HOT_CUES).contains(&i) {
                            if let ActionValue::Pressed(p) = v {
                                c.send(Command::HotCue { deck, slot: i - 1, action: if p { HotCueAction::Press } else { HotCueAction::Release } })
                            }
                        }
                    }
                }
                ["hotcue_delete", n] if pressed => {
                    if let Ok(i) = n.parse::<usize>() {
                        if (1..=NUM_HOT_CUES).contains(&i) {
                            c.send(Command::HotCue { deck, slot: i - 1, action: HotCueAction::Delete })
                        }
                    }
                }
                ["load"] if pressed => c.out.event("midi.action", json!({"action": action})),
                ["start"] if pressed => c.send(Command::Seek { deck, pos: 0.0 }),
                ["slip"] if pressed => c.send(Command::SetSlip { deck, on: !ds.map(|s| s.slip).unwrap_or(false) }),
                ["brake"] if pressed => c.send(Command::Brake { deck, seconds: 1.5 }),
                ["loop", b] if pressed => {
                    if let Ok(beats) = b.parse::<f64>() {
                        c.send(Command::AutoLoop { deck, beats })
                    }
                }
                ["jump", b] if pressed => {
                    if let Ok(beats) = b.parse::<f64>() {
                        c.send(Command::BeatJump { deck, beats })
                    }
                }
                _ => {}
            }
        }
        ["fx", d, s, what] => {
            let unit = if d.eq_ignore_ascii_case("a") { 0 } else { 1 };
            let Ok(slot) = s.parse::<usize>() else { return };
            if slot == 0 || slot > crate::rt::FX_SLOTS {
                return;
            }
            let mut args = json!({"unit": unit, "slot": slot - 1});
            match (*what, v) {
                ("on", ActionValue::Pressed(true)) => args["on"] = json!(!c.fx_state[unit][slot - 1].on),
                ("wet", ActionValue::Absolute(x)) => args["wet"] = json!(x),
                ("p1", ActionValue::Absolute(x)) => args["p1"] = json!(x),
                _ => return,
            }
            if let Some(Ok(state)) = c.handle_request(Request { id: 0, cmd: "fx.set".into(), args }) {
                c.out.event("fx.changed", state);
            }
        }
        ["mixer", p] => {
            if let Some(x) = absf(v) {
                match *p {
                    "crossfader" => c.send(Command::SetCrossfader { value: x }),
                    "master" => c.send(Command::SetMaster { value: x }),
                    "cue_mix" => c.send(Command::SetCueMix { value: x }),
                    "headphone" => c.send(Command::SetHeadphone { value: x }),
                    _ => {}
                }
            }
        }
        ["browser", _] => {
            if !matches!(v, ActionValue::Pressed(false)) {
                c.out.event("midi.action", json!({"action": action, "delta": (rel(v).unwrap_or(0) as f64 * c.midi_opts.browse).round() as i64}))
            }
        }
        _ => {}
    }
    // Let the UI reflect hardware moves (faders/knobs).
    if let ActionValue::Absolute(x) = v {
        c.out.event("midi.control", json!({"action": action, "value": x}));
    }
}

/// Knob 0..1 → EQ gain: 0 = kill, 0.5 = unity, 1 = +6 dB.
pub fn knob_to_eq(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x < 0.02 {
        0.0
    } else if x <= 0.5 {
        // -inf .. 0 dB, logarithmic: 0.02 → -40 dB
        10f32.powf((x - 0.5) / 0.48 * 40.0 / 20.0)
    } else {
        10f32.powf((x - 0.5) / 0.5 * 6.0 / 20.0)
    }
}
