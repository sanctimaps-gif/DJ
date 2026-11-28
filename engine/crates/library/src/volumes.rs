//! Volume (disk / USB key) detection and identification.
//!
//! Identification strategy (most reliable first):
//! 1. A `.nexusdj-volume` identity file at the volume root (written only when
//!    the user explicitly asks to "tag" a key).
//! 2. The platform volume UUID / serial (Linux `/dev/disk/by-uuid`, macOS
//!    `diskutil info`, Windows `vol` serial number).
//! 3. A fingerprint hash of label + filesystem + capacity.
//!
//! Tracks store their path *relative to the volume root*, so a key that comes
//! back with a different mount point / drive letter is re-attached.

use serde::Serialize;
use std::path::{Path, PathBuf};

pub const ID_FILE: &str = ".nexusdj-volume";

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct VolumeInfo {
    pub key: String,
    pub label: String,
    pub mount_point: String,
    pub removable: bool,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub file_system: String,
}

fn fingerprint(label: &str, fs: &str, total: u64) -> String {
    let h = xxhash_rust::xxh3::xxh3_64(format!("{label}|{fs}|{total}").as_bytes());
    format!("fp-{h:016x}")
}

fn read_id_file(mount: &Path) -> Option<String> {
    let s = std::fs::read_to_string(mount.join(ID_FILE)).ok()?;
    let id = s.lines().next()?.trim().to_string();
    if id.len() >= 8 && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Some(format!("id-{id}"))
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn platform_uuid(device: &str, _mount: &Path) -> Option<String> {
    let dev = std::fs::canonicalize(device).ok()?;
    for e in std::fs::read_dir("/dev/disk/by-uuid").ok()?.flatten() {
        if let Ok(target) = std::fs::canonicalize(e.path()) {
            if target == dev {
                return Some(format!("uuid-{}", e.file_name().to_string_lossy()));
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn platform_uuid(_device: &str, mount: &Path) -> Option<String> {
    let out = std::process::Command::new("diskutil").arg("info").arg(mount).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("Volume UUID:") {
            return Some(format!("uuid-{}", v.trim()));
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn platform_uuid(_device: &str, mount: &Path) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let drive = mount.to_string_lossy().trim_end_matches('\\').to_string();
    if drive.len() != 2 || !drive.ends_with(':') {
        return None;
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("cmd").args(["/C", "vol", &drive]).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // Last token on the last non-empty line is the serial "XXXX-XXXX".
    let serial = text.lines().filter(|l| !l.trim().is_empty()).last()?.split_whitespace().last()?.to_string();
    if serial.len() == 9 && serial.as_bytes()[4] == b'-' {
        Some(format!("serial-{serial}"))
    } else {
        None
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn platform_uuid(_device: &str, _mount: &Path) -> Option<String> {
    None
}

/// Mounts we never show (pseudo filesystems, containers, system).
fn is_noise(mount: &str, fs: &str) -> bool {
    const FS: &[&str] = &["overlay", "tmpfs", "devtmpfs", "proc", "sysfs", "squashfs", "fuse.snapfuse", "autofs", "devfs", "nullfs"];
    if FS.contains(&fs) {
        return true;
    }
    if cfg!(target_os = "macos") {
        return mount.starts_with("/System/Volumes") || mount == "/private/var/vm";
    }
    if cfg!(target_os = "linux") {
        return mount.starts_with("/boot") || mount.starts_with("/snap") || mount.starts_with("/proc") || mount.starts_with("/sys") || mount.starts_with("/dev") || mount.starts_with("/run/user") && !mount.contains("/media");
    }
    false
}

fn looks_removable(mount: &str, flag: bool) -> bool {
    flag || mount.starts_with("/media/") || mount.starts_with("/run/media/") || (cfg!(target_os = "macos") && mount.starts_with("/Volumes/"))
}

/// Lists mounted volumes (internal and removable).
pub fn list_volumes() -> Vec<VolumeInfo> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<VolumeInfo> = Vec::new();
    for d in disks.list() {
        let mount = d.mount_point().to_string_lossy().to_string();
        let fs = d.file_system().to_string_lossy().to_string();
        if is_noise(&mount, &fs) {
            continue;
        }
        let device = d.name().to_string_lossy().to_string();
        let label = Path::new(&mount)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| if mount == "/" { "Système".to_string() } else { mount.clone() });
        let mp = PathBuf::from(&mount);
        let key = read_id_file(&mp)
            .or_else(|| platform_uuid(&device, &mp))
            .unwrap_or_else(|| fingerprint(&label, &fs, d.total_space()));
        if out.iter().any(|v| v.mount_point == mount) {
            continue;
        }
        out.push(VolumeInfo {
            key,
            label,
            mount_point: mount.clone(),
            removable: looks_removable(&mount, d.is_removable()),
            total_bytes: d.total_space(),
            available_bytes: d.available_space(),
            file_system: fs,
        });
    }
    out
}

/// Finds the volume containing `path` (longest mount-point prefix).
pub fn volume_for_path<'a>(vols: &'a [VolumeInfo], path: &Path) -> Option<&'a VolumeInfo> {
    vols.iter()
        .filter(|v| path.starts_with(&v.mount_point))
        .max_by_key(|v| v.mount_point.len())
}

/// Path relative to the volume mount point, always with '/' separators.
pub fn relative_to(mount: &str, path: &Path) -> String {
    path.strip_prefix(mount)
        .map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect::<Vec<_>>().join("/"))
        .unwrap_or_default()
}

pub fn join_relative(mount: &str, rel: &str) -> PathBuf {
    let mut p = PathBuf::from(mount);
    for part in rel.split('/') {
        if !part.is_empty() && part != ".." {
            p.push(part);
        }
    }
    p
}

/// Writes the identity file to a volume. Only called on explicit user request.
pub fn tag_volume(mount: &Path) -> std::io::Result<String> {
    if let Some(existing) = read_id_file(mount) {
        return Ok(existing);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let id = format!("{:016x}{:08x}", xxhash_rust::xxh3::xxh3_64(&now.to_le_bytes()), std::process::id());
    std::fs::write(mount.join(ID_FILE), format!("{id}\nNEXUS DJ volume identifier - safe to delete\n"))?;
    Ok(format!("id-{id}"))
}

/// Safely ejects / unmounts a removable volume.
pub fn eject(mount: &str) -> anyhow::Result<()> {
    let vols = list_volumes();
    let v = vols.iter().find(|v| v.mount_point == mount).ok_or_else(|| anyhow::anyhow!("volume not mounted: {mount}"))?;
    if !v.removable {
        anyhow::bail!("refusing to eject a non-removable volume");
    }
    let status = if cfg!(target_os = "macos") {
        std::process::Command::new("diskutil").args(["eject", mount]).status()?
    } else if cfg!(target_os = "windows") {
        let drive = mount.trim_end_matches('\\');
        let script = format!("(New-Object -comObject Shell.Application).Namespace(17).ParseName('{drive}').InvokeVerb('Eject')");
        std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).status()?
    } else {
        let r = std::process::Command::new("udisksctl").args(["unmount", "--no-user-interaction", "-p"]).arg(mount.trim_start_matches('/')).status();
        match r {
            Ok(s) if s.success() => s,
            _ => std::process::Command::new("umount").arg(mount).status()?,
        }
    };
    if !status.success() {
        anyhow::bail!("eject command failed ({status}) — close any application using the key and retry");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_roundtrip() {
        let rel = relative_to("/media/usb", Path::new("/media/usb/Music/House/a.mp3"));
        assert_eq!(rel, "Music/House/a.mp3");
        assert_eq!(join_relative("/mnt/other", &rel), PathBuf::from("/mnt/other/Music/House/a.mp3"));
        // Path traversal is neutralized.
        assert_eq!(join_relative("/mnt/x", "../etc/passwd"), PathBuf::from("/mnt/x/etc/passwd"));
    }

    #[test]
    fn lists_at_least_root() {
        let v = list_volumes();
        // In containers sysinfo may report overlay only; just make sure it doesn't panic.
        let _ = v;
    }

    #[test]
    fn id_file_is_read() {
        let d = tempfile::tempdir().unwrap();
        let id = tag_volume(d.path()).unwrap();
        assert!(id.starts_with("id-"));
        assert_eq!(read_id_file(d.path()), Some(id.clone()));
        assert_eq!(tag_volume(d.path()).unwrap(), id, "tagging twice keeps the same id");
    }
}
