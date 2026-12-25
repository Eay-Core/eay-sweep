//! Finished scans on disk: one JSON file per folder, so reports survive a restart. Next to it,
//! a `.jsonl.gz` file holds the reports of the big folders inside, one per line.

use crate::fs_util::{write_atomic, write_atomic_with};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;
use sweep_domain::entities::saved_scan::SavedScan;
use sweep_domain::entities::scan_report::ScanReport;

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

    /// Keeps the reports of the folders inside `root` that its scan produced along the way.
    /// Each line is the folder as a JSON string, a tab, and its [`SavedScan`].
    pub fn save_inside(
        &self,
        root: &Path,
        scanned_unix: i64,
        inside: Vec<ScanReport>,
    ) -> std::io::Result<()> {
        let _writing = self.lock();
        write_inside(&inside_file(&self.file(root)), |w| {
            for report in inside {
                let scan = SavedScan::new(report, scanned_unix, None);
                // A path that is not valid text can't be saved: that folder is scanned instead.
                if let (Ok(root), Ok(scan)) = (
                    serde_json::to_vec(&scan.report.root),
                    serde_json::to_vec(&scan),
                ) {
                    w.write_all(&[&root, b"\t".as_slice(), &scan, b"\n"].concat())?;
                }
            }
            Ok(())
        })
    }

    /// The newest report of `root` that came out of scanning a folder above it.
    pub fn load_inside(&self, root: &Path) -> Option<SavedScan> {
        let mut key = serde_json::to_vec(root).ok()?;
        key.push(b'\t');
        root.ancestors()
            .skip(1)
            .filter_map(|above| {
                let bytes = read_inside(&inside_file(&self.file(above)))?;
                let line = bytes
                    .split(|b| *b == b'\n')
                    .find_map(|l| l.strip_prefix(key.as_slice()))?;
                serde_json::from_slice::<SavedScan>(line).ok()
            })
            .max_by_key(|scan| scan.scanned_unix)
    }

    pub fn save(&self, scan: &SavedScan) -> std::io::Result<()> {
        let json = serde_json::to_vec(scan).map_err(std::io::Error::other)?;
        let _writing = self.lock();
        write_atomic(&self.file(&scan.report.root), &json)?;
        self.trim();
        Ok(())
    }

    /// Marks the scans whose sizes changed because files at `paths` were moved, so they are
    /// refreshed when shown next. Reports from a scan above them are dropped.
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
            if touched {
                drop_touched(&inside_file(&file), paths.clone());
            }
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
            remove(&file);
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
            remove(&file);
        }
    }
}

/// Where the reports of the folders inside a saved scan are kept.
fn inside_file(saved: &Path) -> PathBuf {
    saved.with_extension("jsonl.gz")
}

/// Compressed because the paths repeat a lot: a few MB instead of tens.
fn write_inside(
    file: &Path,
    write: impl FnOnce(&mut dyn Write) -> std::io::Result<()>,
) -> std::io::Result<()> {
    write_atomic_with(file, |w| {
        let mut gz = GzEncoder::new(w, Compression::fast());
        write(&mut gz)?;
        gz.finish().map(drop)
    })
}

fn read_inside(file: &Path) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    GzDecoder::new(std::fs::File::open(file).ok()?)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// Removes a saved scan. The reports inside go first, so they never outlive it.
fn remove(saved: &Path) {
    let _ = std::fs::remove_file(inside_file(saved));
    let _ = std::fs::remove_file(saved);
}

/// Drops the reports in `file` whose sizes changed because files at `paths` were moved.
fn drop_touched<'a>(file: &Path, paths: impl Iterator<Item = &'a Path> + Clone) {
    let Some(bytes) = read_inside(file) else {
        let _ = std::fs::remove_file(file);
        return;
    };
    let kept = |line: &&[u8]| {
        let key = line.split(|b| *b == b'\t').next().unwrap_or_default();
        serde_json::from_slice::<PathBuf>(key).is_ok_and(|root| {
            !paths
                .clone()
                .any(|p| p.starts_with(&root) || root.starts_with(p))
        })
    };
    let written = write_inside(file, |w| {
        bytes
            .split_inclusive(|b| *b == b'\n')
            .filter(kept)
            .try_for_each(|line| w.write_all(line))
    });
    if written.is_err() {
        // Better to scan again than to show sizes from before the change.
        let _ = std::fs::remove_file(file);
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
    fn keeps_the_reports_inside_a_scan_until_a_change_touches_them() {
        let dir = std::env::temp_dir().join(format!("sweep-scans-{}", uuid::Uuid::new_v4()));
        let store = ScanStore::new(dir.clone());
        let has = |root: &str| store.load_inside(Path::new(root)).is_some();
        let inside = |roots: &[&str]| roots.iter().map(|r| scan(r).report).collect();
        store
            .save_inside(
                Path::new("/home"),
                100,
                inside(&["/home/a", "/home/a/target", "/home/ab"]),
            )
            .unwrap();
        store.save(&scan("/home")).unwrap();
        assert!(has("/home/a") && has("/home/a/target") && has("/home/ab"));
        assert!(!has("/home") && !has("/home/a/tar"));

        // The newest scan above a folder wins.
        store
            .save_inside(Path::new("/home/a"), 200, inside(&["/home/a/target"]))
            .unwrap();
        store.save(&scan("/home/a")).unwrap();
        let target = store.load_inside(Path::new("/home/a/target")).unwrap();
        assert_eq!(target.scanned_unix, 200);

        store.mark_outdated([Path::new("/home/a/target/debug")].into_iter());
        assert!(!has("/home/a") && !has("/home/a/target"));
        assert!(has("/home/ab"), "untouched");
        store.clear();
        assert!(!has("/home/ab"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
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
