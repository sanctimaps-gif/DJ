//! `nexus-engine` — native audio engine process spawned by the Electron app.
//!
//! Usage: nexus-engine --data-dir <dir> [--null-audio] [--no-volume-watch] [--no-midi] [--verbose]
//!        nexus-engine --list-devices
//!        nexus-engine --version

use nexus_engine::controller::{Controller, Options};
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let val = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    if has("--version") {
        println!("nexus-engine {}", nexus_engine::controller::VERSION);
        return;
    }
    if has("--list-devices") {
        println!("{}", serde_json::to_string_pretty(&nexus_engine::audio::list_devices()).unwrap());
        return;
    }
    let data_dir = val("--data-dir").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("nexus-dj"));
    nexus_engine::logging::init(Some(&data_dir.join("logs")), has("--verbose"));
    log::info!("nexus-engine {} starting, data dir {}", nexus_engine::controller::VERSION, data_dir.display());
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let opts = Options {
        data_dir,
        force_null_audio: has("--null-audio"),
        watch_volumes: !has("--no-volume-watch"),
        midi: !has("--no-midi"),
        analysis_workers: (cpus.saturating_sub(2)).clamp(1, 3),
    };
    let stdin = std::io::BufReader::new(std::io::stdin());
    let stdout = std::io::stdout();
    if let Err(e) = Controller::run(opts, stdin, stdout) {
        log::error!("fatal: {e:#}");
        eprintln!("fatal: {e:#}");
        std::process::exit(1);
    }
    log::info!("nexus-engine stopped");
}
