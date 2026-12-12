//! Mounted drives (partitions / volumes) with their capacity, for the Drives list.

use std::path::{Path, PathBuf};
use sysinfo::{DiskRefreshKind, Disks};

/// One mounted volume a user would recognise as a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    pub label: String,
    pub mount: PathBuf,
    pub total: u64,
    pub available: u64,
    pub removable: bool,
}

impl Drive {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

/// Every user-facing drive: `C:\`, `D:\` on Windows; `/` and `/Volumes/*` on macOS; `/`,
/// `/home` and media/mnt mounts on Linux. System, pseudo and empty volumes are left out.
pub fn list_drives() -> Vec<Drive> {
    let Ok(disks) =
        Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage())
    else {
        return Vec::new();
    };
    let mut drives: Vec<Drive> = disks
        .iter()
        .filter(|d| {
            is_user_drive(
                d.mount_point(),
                &d.file_system().to_string_lossy(),
                d.total_space(),
            )
        })
        .map(|d| Drive {
            label: label(d.mount_point(), &d.name().to_string_lossy()),
            mount: d.mount_point().to_path_buf(),
            total: d.total_space(),
            available: d.available_space(),
            removable: d.is_removable(),
        })
        .collect();
    drives.sort_by(|a, b| a.mount.cmp(&b.mount));
    drives.dedup_by(|a, b| a.mount == b.mount);
    drives
}

const PSEUDO_FS: &[&str] = &[
    "tmpfs", "devtmpfs", "squashfs", "overlay", "efivarfs", "ramfs", "autofs", "devfs", "proc",
    "sysfs", "nullfs",
];
/// Unix mount roots that hold system volumes, not user data.
const SYSTEM_MOUNTS: &[&str] = &[
    "/System/Volumes",
    "/private",
    "/boot",
    "/snap",
    "/proc",
    "/sys",
    "/dev",
    "/run",
    "/var",
    "/tmp",
    "/efi",
];

fn is_user_drive(mount: &Path, fs: &str, total: u64) -> bool {
    if total == 0 || PSEUDO_FS.contains(&fs) {
        return false;
    }
    let m = mount.to_string_lossy();
    // Removable media on Linux lives under /run/media.
    m.starts_with("/run/media/")
        || !SYSTEM_MOUNTS
            .iter()
            .any(|s| m == *s || m.starts_with(&format!("{s}/")))
}

/// "Data (D:)" on Windows, the volume name on macOS, the mount point elsewhere.
fn label(mount: &Path, name: &str) -> String {
    let m = mount.to_string_lossy();
    let drive = m.trim_end_matches(['\\', '/']);
    if drive.len() == 2 && drive.ends_with(':') {
        return if name.is_empty() {
            drive.to_string()
        } else {
            format!("{name} ({drive})")
        };
    }
    if cfg!(target_os = "macos") && !name.is_empty() {
        return name.to_string();
    }
    m.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_user_drives_only() {
        let keep = |m: &str, fs: &str| is_user_drive(Path::new(m), fs, 1);
        for m in [
            "/",
            "/Volumes/USB",
            "/home",
            "/mnt/data",
            "/run/media/me/USB",
            "C:\\",
            "D:\\",
        ] {
            assert!(keep(m, "apfs"), "{m}");
        }
        for m in [
            "/System/Volumes/Data",
            "/boot/efi",
            "/snap/core/1",
            "/run/user/1000",
            "/private/var/vm",
        ] {
            assert!(!keep(m, "apfs"), "{m}");
        }
        assert!(!keep("/dev/shm", "tmpfs"));
        assert!(!keep("/data", "overlay"));
        assert!(!is_user_drive(Path::new("/Volumes/Empty"), "apfs", 0));
    }

    #[test]
    fn labels_windows_drives_with_letter() {
        assert_eq!(label(Path::new("C:\\"), "Windows"), "Windows (C:)");
        assert_eq!(label(Path::new("D:\\"), ""), "D:");
    }

    #[test]
    fn lists_the_root_drive() {
        let drives = list_drives();
        assert!(drives.iter().any(|d| d.total > 0 && d.used() <= d.total));
    }
}
