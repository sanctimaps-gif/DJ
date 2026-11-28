//! Analysis on real encoded files (decoded through nexus-media).
use nexus_analysis::*;
use std::path::PathBuf;

fn fx(n: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(n) }

#[test]
fn analyze_fixture_formats() {
    for f in ["loop128_am.wav", "loop128_am.mp3", "loop128_am.flac", "loop128_am.m4a"] {
        let d = nexus_media::decode_file(&fx(f), None, None).unwrap();
        let r = analyze(&d.left, &d.right, d.sample_rate, &AnalysisOptions::default());
        assert!((r.bpm - 128.0).abs() < 0.05, "{f}: bpm {}", r.bpm);
        assert_eq!(r.camelot, "8A", "{f}: key {}", r.key_name);
        // Kick at t = 0 → first beat ~0 (allow encoder delay for lossy formats).
        let p = 60.0 / 128.0;
        let d0 = r.first_beat.min(p - r.first_beat);
        assert!(d0 < 0.06, "{f}: first beat {}", r.first_beat);
    }
}

#[test]
fn analyze_c_major_100() {
    let d = nexus_media::decode_file(&fx("loop100_c.wav"), None, None).unwrap();
    let r = analyze(&d.left, &d.right, d.sample_rate, &AnalysisOptions::default());
    assert!((r.bpm - 100.0).abs() < 0.05, "bpm {}", r.bpm);
    assert_eq!(r.camelot, "8B", "key {}", r.key_name);
}
