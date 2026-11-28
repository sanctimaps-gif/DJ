//! Library integration tests: import, metadata, search/sort/filter, playlists,
//! cues/loops persistence, analysis corrections, USB disconnect/reconnect,
//! missing files, backup/restore.
use nexus_library::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn fixtures() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures") }

struct Env { _dir: tempfile::TempDir, root: PathBuf, usb: PathBuf, lib: Library }

fn setup() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let usb = root.join("usb_mount_1");
    std::fs::create_dir_all(usb.join("Music/House")).unwrap();
    std::fs::create_dir_all(usb.join("Music/Other")).unwrap();
    for (src, dst) in [
        ("with_cover.mp3", "Music/House/Nexus Test - Fixture Loop.mp3"),
        ("loop128_am.flac", "Music/House/loop.flac"),
        ("loop128_am.m4a", "Music/Other/loop.m4a"),
        ("loop100_c.wav", "Music/Other/Some Artist - Hundred.wav"),
        ("not_audio.mp3", "Music/Other/broken.mp3"),
    ] {
        std::fs::copy(fixtures().join(src), usb.join(dst)).unwrap();
    }
    std::fs::write(usb.join("Music/readme.txt"), "ignored").unwrap();
    let lib = Library::open(&root.join("db/library.db"), &root.join("cache")).unwrap();
    Env { _dir: dir, root, usb, lib }
}

fn usb_vol(mount: &Path) -> VolumeInfo {
    VolumeInfo { key: "uuid-TEST-KEY".into(), label: "DJKEY".into(), mount_point: mount.to_string_lossy().into(),
        removable: true, total_bytes: 16_000_000_000, available_bytes: 8_000_000_000, file_system: "vfat".into() }
}

fn import(env: &mut Env) -> ScanReport {
    let vols = vec![usb_vol(&env.usb)];
    env.lib.sync_volumes(&vols).unwrap();
    env.lib.import_paths_on(&[env.usb.clone()], &vols, &mut |_| {}, &AtomicBool::new(false)).unwrap()
}

#[test]
fn import_folder_reads_metadata_and_skips_non_audio() {
    let mut env = setup();
    let r = import(&mut env);
    assert_eq!(r.scanned, 5, "{r:?}");
    assert_eq!(r.added, 5, "broken files are still referenced (decode errors are reported at load)");
    let page = env.lib.query_tracks(&TrackQuery { sort: vec![SortSpec { column: "title".into(), desc: false }], ..Default::default() }).unwrap();
    assert_eq!(page.total, 5);
    let fx = page.rows.iter().find(|t| t.title == "Fixture Loop" && t.path.ends_with(".mp3")).unwrap();
    assert_eq!(fx.artist, "Nexus Test");
    assert_eq!(fx.album, "Fixtures");
    assert_eq!(fx.genre, "House");
    assert_eq!(fx.year, Some(2024));
    assert!(!fx.artwork.is_empty());
    assert!(env.lib.artwork_path(&fx.artwork).is_some());
    let hundred = page.rows.iter().find(|t| t.title == "Hundred").unwrap();
    assert_eq!(hundred.artist, "Some Artist", "filename fallback");
    // Re-import is idempotent: no duplicates.
    let r2 = import(&mut env);
    assert_eq!(r2.added, 0);
    assert_eq!(r2.unchanged, 5);
    assert_eq!(env.lib.stats().unwrap().tracks, 5);
}

#[test]
fn search_sort_and_filters() {
    let mut env = setup();
    import(&mut env);
    let ids: Vec<i64> = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().map(|r| r.id).collect();
    // Give each track analysis values.
    let data = [(128.0, "8A"), (124.0, "9A"), (100.0, "8B"), (140.0, "3B"), (126.0, "7A")];
    for (id, (bpm, key)) in ids.iter().zip(data.iter()) {
        env.lib.save_analysis(*id, &AnalysisData { bpm: *bpm, camelot: key.to_string(), first_beat: 0.0, ..Default::default() }).unwrap();
    }
    let q = |lib: &Library, q: TrackQuery| lib.query_tracks(&q).unwrap().rows;
    let asc = q(&env.lib, TrackQuery { sort: vec![SortSpec { column: "bpm".into(), desc: false }], ..Default::default() });
    let bpms: Vec<f64> = asc.iter().map(|r| r.bpm.unwrap()).collect();
    assert_eq!(bpms, vec![100.0, 124.0, 126.0, 128.0, 140.0]);
    let desc = q(&env.lib, TrackQuery { sort: vec![SortSpec { column: "bpm".into(), desc: true }], ..Default::default() });
    assert_eq!(desc[0].bpm, Some(140.0));
    let cam = q(&env.lib, TrackQuery { sort: vec![SortSpec { column: "camelot".into(), desc: false }], ..Default::default() });
    let c: Vec<String> = cam.iter().map(|r| r.camelot.clone()).collect();
    assert_eq!(c, vec!["3B", "7A", "8A", "8B", "9A"]);
    // Multi-criteria: genre then bpm desc.
    let multi = q(&env.lib, TrackQuery { sort: vec![SortSpec { column: "genre".into(), desc: false }, SortSpec { column: "bpm".into(), desc: true }], ..Default::default() });
    assert_eq!(multi.len(), 5);
    // Filters
    let f = q(&env.lib, TrackQuery { bpm_min: Some(120.0), bpm_max: Some(130.0), ..Default::default() });
    assert_eq!(f.len(), 3);
    let f = q(&env.lib, TrackQuery { camelot: vec!["8a".into(), "9A".into(), "7A".into()], ..Default::default() });
    assert_eq!(f.len(), 3);
    let f = q(&env.lib, TrackQuery { search: "fixture house".into(), ..Default::default() });
    assert_eq!(f.len(), 3, "mp3, flac and m4a fixtures are all tagged 'Fixture Loop' / House");
    let f = q(&env.lib, TrackQuery { search: "HUNDRED some".into(), ..Default::default() });
    assert_eq!(f.len(), 1);
    let f = q(&env.lib, TrackQuery { search: "8B".into(), ..Default::default() });
    assert_eq!(f.len(), 1);
    let f = q(&env.lib, TrackQuery { artist: Some("nexus test".into()), ..Default::default() });
    assert_eq!(f.len(), 3);
    let f = q(&env.lib, TrackQuery { search: "100%_".into(), ..Default::default() });
    assert_eq!(f.len(), 0, "LIKE wildcards are escaped");
    assert!(env.lib.distinct_values("artist").unwrap().contains(&"Nexus Test".to_string()));
}

#[test]
fn analysis_corrections_keep_original() {
    let mut env = setup();
    import(&mut env);
    let id = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows[0].id;
    env.lib.save_analysis(id, &AnalysisData { bpm: 64.0, camelot: "8A".into(), first_beat: 0.1, transients: vec![0.5, 1.0], ..Default::default() }).unwrap();
    env.lib.set_bpm(id, Some(128.0)).unwrap();
    env.lib.set_key(id, Some("F#m")).unwrap();
    env.lib.set_grid(id, Some(0.12)).unwrap();
    let a = env.lib.get_analysis(id).unwrap().unwrap();
    assert_eq!(a.bpm_detected, Some(64.0));
    assert_eq!(a.bpm_corrected, Some(128.0));
    assert_eq!(a.key_detected, "8A");
    assert_eq!(a.key_corrected.as_deref(), Some("11A"));
    assert_eq!(a.effective_first_beat(), Some(0.12));
    assert_eq!(a.transients, vec![0.5, 1.0]);
    let t = env.lib.track(id).unwrap().unwrap();
    assert_eq!(t.bpm, Some(128.0));
    assert_eq!(t.camelot, "11A");
    assert_eq!(t.key_name, "F#m");
    // Re-analysis keeps the corrections.
    env.lib.save_analysis(id, &AnalysisData { bpm: 65.0, camelot: "8A".into(), ..Default::default() }).unwrap();
    assert_eq!(env.lib.track(id).unwrap().unwrap().bpm, Some(128.0));
    env.lib.set_bpm(id, None).unwrap();
    assert_eq!(env.lib.track(id).unwrap().unwrap().bpm, Some(65.0));
    assert!(env.lib.set_key(id, Some("H#")).is_err());
    assert!(env.lib.set_bpm(id, Some(1000.0)).is_err());
}

#[test]
fn playlists_crud_and_order() {
    let mut env = setup();
    import(&mut env);
    let ids: Vec<i64> = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().map(|r| r.id).collect();
    let p = env.lib.create_playlist("Warm up", None).unwrap();
    env.lib.rename_playlist(p, "Warm-up set").unwrap();
    assert_eq!(env.lib.add_to_playlist(p, &[ids[0], ids[1], ids[2], ids[0]]).unwrap(), 4);
    let rows = env.lib.query_tracks(&TrackQuery { source: Source::Playlist { id: p }, ..Default::default() }).unwrap().rows;
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![ids[0], ids[1], ids[2], ids[0]]);
    let entries: Vec<i64> = rows.iter().map(|r| r.entry_id.unwrap()).collect();
    env.lib.reorder_playlist(p, &[entries[2], entries[0], entries[3], entries[1]]).unwrap();
    let rows = env.lib.query_tracks(&TrackQuery { source: Source::Playlist { id: p }, ..Default::default() }).unwrap().rows;
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![ids[2], ids[0], ids[0], ids[1]]);
    env.lib.remove_from_playlist(p, &[entries[3]]).unwrap();
    let pls = env.lib.playlists().unwrap();
    assert_eq!(pls[0].name, "Warm-up set");
    assert_eq!(pls[0].track_count, 3);
    assert!(env.lib.create_playlist("   ", None).is_err());
    env.lib.delete_playlist(p).unwrap();
    assert!(env.lib.playlists().unwrap().is_empty());
    assert_eq!(env.lib.stats().unwrap().tracks, 5, "deleting a playlist keeps the tracks");
}

#[test]
fn favorites_history_recent() {
    let mut env = setup();
    import(&mut env);
    let ids: Vec<i64> = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().map(|r| r.id).collect();
    env.lib.set_favorite(&[ids[1]], true).unwrap();
    let fav = env.lib.query_tracks(&TrackQuery { source: Source::Favorites, ..Default::default() }).unwrap();
    assert_eq!(fav.total, 1);
    env.lib.record_play(ids[0], "A", 1).unwrap();
    env.lib.record_play(ids[2], "B", 1).unwrap();
    env.lib.record_play(ids[0], "A", 1).unwrap();
    let h = env.lib.query_tracks(&TrackQuery { source: Source::History, ..Default::default() }).unwrap();
    assert_eq!(h.total, 3);
    assert!(h.rows[0].played_at.is_some());
    let r = env.lib.query_tracks(&TrackQuery { source: Source::Recent, ..Default::default() }).unwrap();
    assert_eq!(r.total, 2);
    assert_eq!(env.lib.track(ids[0]).unwrap().unwrap().play_count, 2);
}

#[test]
fn hot_cues_and_loops_persist() {
    let mut env = setup();
    import(&mut env);
    let id = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows[0].id;
    for slot in 0..8 {
        env.lib.set_hot_cue(id, &HotCue { slot, position: slot as f64 * 1.5, color: "#3b82f6".into(), name: format!("Cue {slot}") }).unwrap();
    }
    env.lib.set_hot_cue(id, &HotCue { slot: 3, position: 9.0, color: "#a855f7".into(), name: "Drop".into() }).unwrap();
    env.lib.set_loop(id, &SavedLoop { slot: 0, start: 1.0, end: 2.875, name: "Intro".into(), color: String::new() }).unwrap();
    assert!(env.lib.set_loop(id, &SavedLoop { slot: 1, start: 3.0, end: 2.0, name: String::new(), color: String::new() }).is_err());
    assert!(env.lib.set_hot_cue(id, &HotCue { slot: 99, position: 0.0, color: String::new(), name: String::new() }).is_err());
    // Reopen the database: values are still there.
    let db = env.lib.db_path().to_path_buf();
    drop(env.lib);
    let lib = Library::open(&db, &env.root.join("cache")).unwrap();
    let cues = lib.hot_cues(id).unwrap();
    assert_eq!(cues.len(), 8);
    assert_eq!(cues[3].name, "Drop");
    assert_eq!(cues[3].position, 9.0);
    assert_eq!(lib.loops(id).unwrap()[0].end, 2.875);
    lib.delete_hot_cue(id, 3).unwrap();
    assert_eq!(lib.hot_cues(id).unwrap().len(), 7);
}

#[test]
fn usb_disconnect_and_reconnect_at_new_mount_point() {
    let mut env = setup();
    import(&mut env);
    let p = env.lib.create_playlist("USB set", None).unwrap();
    let ids: Vec<i64> = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().map(|r| r.id).collect();
    env.lib.add_to_playlist(p, &ids).unwrap();
    env.lib.set_hot_cue(ids[0], &HotCue { slot: 0, position: 4.0, color: String::new(), name: String::new() }).unwrap();

    // Unplug: the mount disappears.
    let moved = env.root.join("usb_mount_2");
    std::fs::rename(&env.usb, &moved).unwrap();
    let ch = env.lib.sync_volumes(&[]).unwrap();
    assert_eq!(ch.unmounted.len(), 1);
    assert_eq!(ch.tracks_unavailable, 5);
    let missing = env.lib.query_tracks(&TrackQuery { source: Source::Missing, ..Default::default() }).unwrap();
    assert_eq!(missing.total, 5);
    // Metadata, playlists and cues are kept.
    assert_eq!(env.lib.playlists().unwrap()[0].track_count, 5);
    assert_eq!(env.lib.hot_cues(ids[0]).unwrap().len(), 1);
    let avail = env.lib.query_tracks(&TrackQuery { available_only: true, ..Default::default() }).unwrap();
    assert_eq!(avail.total, 0);

    // Re-plug with a different mount point (other drive letter): restored.
    let ch = env.lib.sync_volumes(&[usb_vol(&moved)]).unwrap();
    assert_eq!(ch.mounted.len(), 1);
    assert_eq!(ch.tracks_restored, 5);
    let rows = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows;
    assert!(rows.iter().all(|r| r.available && r.path.starts_with(moved.to_str().unwrap())), "{rows:?}");
    // Files were never deleted.
    assert!(moved.join("Music/House/loop.flac").exists());
}

#[test]
fn moved_file_is_relinked_not_duplicated() {
    let mut env = setup();
    import(&mut env);
    let other = env.root.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::rename(env.usb.join("Music/House/loop.flac"), other.join("renamed.flac")).unwrap();
    let (missing, _) = env.lib.check_missing().unwrap();
    assert_eq!(missing, 1);
    let n = env.lib.relocate_missing(&other, &AtomicBool::new(false)).unwrap();
    assert_eq!(n, 1);
    assert_eq!(env.lib.stats().unwrap().missing, 0);
    // Importing the folder again doesn't duplicate.
    let r = env.lib.import_paths_on(&[other.clone()], &[], &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.added, 0);
    assert_eq!(env.lib.stats().unwrap().tracks, 5);
}

#[test]
fn backup_and_restore() {
    let mut env = setup();
    import(&mut env);
    let p = env.lib.create_playlist("Keep me", None).unwrap();
    let backup = env.root.join("backup/nexus-backup.db");
    env.lib.backup_to(&backup).unwrap();
    env.lib.delete_playlist(p).unwrap();
    let ids: Vec<i64> = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().map(|r| r.id).collect();
    env.lib.remove_tracks(&ids).unwrap();
    assert_eq!(env.lib.stats().unwrap().tracks, 0);
    env.lib.restore_from(&backup).unwrap();
    assert_eq!(env.lib.stats().unwrap().tracks, 5);
    assert_eq!(env.lib.playlists().unwrap()[0].name, "Keep me");
    assert!(env.lib.integrity_check().unwrap());
    // Invalid backup is rejected and the library is untouched.
    let bogus = env.root.join("bogus.db");
    std::fs::write(&bogus, b"garbage").unwrap();
    assert!(env.lib.restore_from(&bogus).is_err());
    assert_eq!(env.lib.stats().unwrap().tracks, 5);
    // Audio files untouched by removal.
    assert!(env.usb.join("Music/House/loop.flac").exists());
}

#[test]
fn settings_midi_profiles_devices() {
    let env = setup();
    env.lib.set_setting("ui.theme", &serde_json::json!("midnight")).unwrap();
    env.lib.set_setting("audio.buffer", &serde_json::json!(256)).unwrap();
    assert_eq!(env.lib.get_setting("ui.theme").unwrap(), Some(serde_json::json!("midnight")));
    assert_eq!(env.lib.all_settings().unwrap().len(), 2);
    let id = env.lib.save_midi_profile("My controller", "DDJ", &serde_json::json!([{"status": 144, "data1": 11, "action": "deck.A.play"}])).unwrap();
    let id2 = env.lib.save_midi_profile("My controller", "DDJ", &serde_json::json!([])).unwrap();
    assert_eq!(id, id2, "same name updates");
    assert_eq!(env.lib.midi_profiles().unwrap().len(), 1);
    env.lib.remember_audio_device("ALSA", "default", &serde_json::json!({"buffer": 256})).unwrap();
    assert_eq!(env.lib.last_audio_device().unwrap().unwrap().1, "default");
}

#[test]
fn migrations_are_versioned() {
    let env = setup();
    assert_eq!(env.lib.schema_version(), nexus_library::schema::CURRENT_VERSION);
}

#[test]
fn cue_point_persists_v2_migration() {
    let mut env = setup();
    import(&mut env);
    let id = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows[0].id;
    env.lib.set_cue_point(id, 12.5).unwrap();
    assert_eq!(env.lib.cue_point(id).unwrap(), 12.5);
    assert_eq!(env.lib.schema_version(), 2);
}

#[test]
fn usb_tracks_copied_into_app_survive_key_removal() {
    let mut env = setup();
    let vols = vec![usb_vol(&env.usb)];
    env.lib.sync_volumes(&vols).unwrap();
    let r = env.lib.import_paths_with(&[env.usb.clone()], &vols, CopyMode::Removable, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r.copied, 5, "{r:?}");
    assert_eq!(r.added, 5);
    let music = env.lib.music_dir();
    let rows = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows;
    assert!(rows.iter().all(|t| t.path.starts_with(music.to_str().unwrap())), "{rows:?}");
    // The key is unplugged and its files are gone: tracks remain available.
    std::fs::remove_dir_all(&env.usb).unwrap();
    env.lib.sync_volumes(&[]).unwrap();
    env.lib.check_missing().unwrap();
    assert_eq!(env.lib.stats().unwrap().missing, 0);
    assert_eq!(env.lib.stats().unwrap().tracks, 5);
    // Importing again doesn't duplicate.
    let r2 = env.lib.import_paths_with(&[music.clone()], &[], CopyMode::Removable, &mut |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(r2.added, 0);
}

#[test]
fn existing_usb_track_copied_keeps_cues_and_playlists() {
    let mut env = setup();
    import(&mut env);
    let id = env.lib.query_tracks(&TrackQuery::default()).unwrap().rows.iter().find(|r| r.path.ends_with("loop.flac")).unwrap().id;
    env.lib.set_hot_cue(id, &HotCue { slot: 0, position: 2.0, color: String::new(), name: "Drop".into() }).unwrap();
    let p = env.lib.create_playlist("Set", None).unwrap();
    env.lib.add_to_playlist(p, &[id]).unwrap();
    let dest = env.lib.copy_track_into_app_on(id, &[]).unwrap();
    assert!(dest.starts_with(env.lib.music_dir()) && dest.exists());
    assert!(env.usb.join("Music/House/loop.flac").exists(), "source is never deleted");
    std::fs::remove_dir_all(&env.usb).unwrap();
    env.lib.check_missing().unwrap();
    let t = env.lib.track(id).unwrap().unwrap();
    assert!(t.available);
    assert_eq!(env.lib.hot_cues(id).unwrap()[0].name, "Drop");
    assert_eq!(env.lib.playlists().unwrap()[0].track_count, 1);
}
