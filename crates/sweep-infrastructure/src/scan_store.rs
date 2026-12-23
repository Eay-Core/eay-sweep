//! Finished scans on disk: one JSON file per folder, so reports survive a restart.

use crate::fs_util::write_atomic;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;
use sweep_domain::entities::saved_scan::SavedScan;

/// Oldest files beyond this many are removed.
const MAX_SAVED: usize = 40;

pub struct ScanStore {
    dir: PathBuf,
    /// One writer at a time: jobs for different folders finish independently.
    writing: Mutex<()>,
}

impl ScanStore {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            writing: Mutex::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn file(&self, root: &Path) -> PathBuf {
        let id = blake3::hash(root.as_os_str().as_encoded_bytes()).to_hex();
        self.dir.join(format!("{}.json", &id[..32]))
    }

    /// The saved scan of `root`; a missing or damaged file is `None`.
    pub fn load(&self, root: &Path) -> Option<SavedScan> {
        let bytes = std::fs::read(self.file(root)).ok()?;
        let scan: SavedScan = serde_json::from_slice(&bytes).ok()?;
        (scan.report.root == root).then_some(scan)
    }

    pub fn save(&self, scan: &SavedScan) -> std::io::Result<()> {
        let json = serde_json::to_vec(scan).map_err(std::io::Error::other)?;
        let _writing = self.lock();
        write_atomic(&self.file(&scan.report.root), &json)?;
        self.trim();
        Ok(())
    }

    /// Marks the scans whose sizes changed because files at `paths` were moved, so they are
    /// refreshed when shown next.
    pub fn mark_outdated<'a>(&self, paths: impl Iterator<Item = &'a Path> + Clone) {
        let _writing = self.lock();
        for (_, file) in self.files() {
            let Some(mut scan) = std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<SavedScan>(&b).ok())
            else {
                continue;
            };
            let root = &scan.report.root;
            let touched = paths
                .clone()
                .any(|p| p.starts_with(root) || root.starts_with(p));
            if touched && !scan.outdated {
                scan.outdated = true;
                if let Ok(json) = serde_json::to_vec(&scan) {
                    let _ = write_atomic(&file, &json);
                }
            }
        }
    }

    /// Forgets every saved scan, e.g. when the exclusion list changed.
    pub fn clear(&self) {
        let _writing = self.lock();
        for (_, file) in self.files() {
            let _ = std::fs::remove_file(file);
        }
    }

    fn files(&self) -> Vec<(SystemTime, PathBuf)> {
        let Ok(read) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        read.flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect()
    }

    fn trim(&self) {
        let mut files = self.files();
        files.sort_unstable_by(|a, b| b.cmp(a));
        for (_, file) in files.into_iter().skip(MAX_SAVED) {
            let _ = std::fs::remove_file(file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::entities::scan_report::ScanReport;

    fn scan(root: &str) -> SavedScan {
        let report = ScanReport {
            root: root.into(),
            total_bytes: 9,
            ..ScanReport::default()
        };
        SavedScan::new(report, 100, None)
    }

    #[test]
    fn marks_only_the_scans_a_change_touches() {
        let dir = std::env::temp_dir().join(format!("sweep-scans-{}", uuid::Uuid::new_v4()));
        let store = ScanStore::new(dir.clone());
        for root in ["/home", "/home/a", "/other"] {
            store.save(&scan(root)).unwrap();
        }
        store.mark_outdated([Path::new("/home/a/target")].into_iter());
        let outdated = |root: &str| store.load(Path::new(root)).unwrap().outdated;
        assert!(outdated("/home") && outdated("/home/a"));
        assert!(!outdated("/other"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keeps_one_scan_per_folder_and_trims_old_ones() {
        let dir = std::env::temp_dir().join(format!("sweep-scans-{}", uuid::Uuid::new_v4()));
        let store = ScanStore::new(dir.clone());
        assert_eq!(store.load(Path::new("/a")), None);
        store.save(&scan("/a")).unwrap();
        assert_eq!(store.load(Path::new("/a")), Some(scan("/a")));
        assert_eq!(store.load(Path::new("/b")), None);

        std::fs::write(store.file(Path::new("/a")), b"{broken").unwrap();
        assert_eq!(store.load(Path::new("/a")), None);

        for i in 0..MAX_SAVED + 5 {
            store.save(&scan(&format!("/r{i}"))).unwrap();
        }
        assert_eq!(store.files().len(), MAX_SAVED);
        store.clear();
        assert!(store.files().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
