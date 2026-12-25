//! Reports kept between runs, and what changed in a folder since an earlier scan.

use super::{Outcome, Worker, lock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use sweep_domain::entities::saved_scan::{SavedScan, SizeChange};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_infrastructure::scan_store::ScanStore;

/// How a folder changed since an earlier scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Growth {
    pub since_unix: i64,
    pub before_bytes: u64,
    pub after_bytes: u64,
    /// Biggest change first.
    pub changes: Vec<SizeChange>,
}

impl Growth {
    fn of(scan: &SavedScan) -> Option<Self> {
        let base = scan.baseline.as_ref()?;
        Some(Self {
            since_unix: base.scanned_unix,
            before_bytes: base.total_bytes,
            after_bytes: scan.report.total_bytes,
            changes: base.changes(&scan.report),
        })
    }
}

impl Worker {
    /// Keeps finished reports in `dir`; without it they last as long as the app runs.
    pub fn init_saved_scans(&self, dir: Option<PathBuf>) {
        lock(&self.shared).scan_store = dir.map(|d| Arc::new(ScanStore::new(d)));
    }

    /// What changed in `root` since an earlier scan, if there was one.
    pub fn growth(&self, root: &Path) -> Option<Arc<Growth>> {
        lock(&self.shared).growth.get(root).cloned()
    }

    fn store_for(&self, root: &Path) -> Option<Arc<ScanStore>> {
        // The Trash changes on its own and is quick to read.
        if crate::trash_dir().is_some_and(|t| t == root) {
            return None;
        }
        lock(&self.shared).scan_store.clone()
    }

    /// Shows the saved report of `root`. `Some(true)` when it is recent enough to keep.
    pub(super) fn show_saved_report(&self, root: &Path) -> Option<bool> {
        let store = self.store_for(root).filter(|_| root.is_dir())?;
        let saved = match (store.load(root), store.load_inside(root)) {
            // A scan of a folder above read this one more recently.
            (own, Some(inside))
                if own
                    .as_ref()
                    .is_none_or(|o| o.scanned_unix < inside.scanned_unix) =>
            {
                SavedScan {
                    junk_rules: inside.junk_rules,
                    ..SavedScan::new(inside.report, inside.scanned_unix, own)
                }
            }
            (own, _) => own?,
        };
        // Access given since then (Full Disk Access on macOS) means there is more to count.
        let opened = saved
            .report
            .unreadable
            .iter()
            .any(|p| std::fs::read_dir(p).is_ok());
        let fresh = !opened && saved.is_fresh(chrono::Utc::now().timestamp());
        let growth = Growth::of(&saved).map(Arc::new);
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(saved.scanned_unix.max(0) as u64);
        let mut s = lock(&self.shared);
        if let Some(g) = growth {
            s.growth.insert(root.to_path_buf(), g);
        }
        s.results.insert(
            root.to_path_buf(),
            Outcome::Ready(Arc::new(saved.report), at),
        );
        Some(fresh)
    }

    /// Saves a new report, with those of the big folders `inside`, and compares it to the
    /// previous one. Best effort: a report that can't be saved is still shown.
    pub(super) fn save_report(
        &self,
        report: ScanReport,
        inside: Vec<ScanReport>,
    ) -> (Arc<ScanReport>, Option<Arc<Growth>>) {
        let Some(store) = self.store_for(&report.root) else {
            return (Arc::new(report), None);
        };
        let previous = store.load(&report.root);
        let scan = SavedScan::new(report, chrono::Utc::now().timestamp(), previous);
        let saved = store
            .save_inside(&scan.report.root, scan.scanned_unix, inside)
            .and_then(|()| store.save(&scan));
        if let Err(e) = saved {
            eprintln!("eay-sweep: scan not saved: {e}");
        }
        let growth = Growth::of(&scan).map(Arc::new);
        (Arc::new(scan.report), growth)
    }

    pub(super) fn mark_saved_outdated(&self, paths: &HashSet<PathBuf>) {
        let store = lock(&self.shared).scan_store.clone();
        if let Some(store) = store {
            store.mark_outdated(paths.iter().map(PathBuf::as_path));
        }
    }
}
