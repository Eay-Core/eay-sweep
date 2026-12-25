use crate::entities::scan_report::{ScanReport, SizedPath};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A finished scan kept on disk, with an earlier one to compare it to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedScan {
    pub scanned_unix: i64,
    pub report: ScanReport,
    pub baseline: Option<ScanBaseline>,
    /// The app moved files in or around this folder after the scan.
    #[serde(default)]
    pub outdated: bool,
    /// The [`SavedScan::JUNK_RULES`] it was made with.
    #[serde(default)]
    pub junk_rules: u32,
}

/// Sizes of an earlier scan of the same folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanBaseline {
    pub scanned_unix: i64,
    pub total_bytes: u64,
    pub children: Vec<SizedPath>,
}

/// How one direct child of the scanned folder changed since the baseline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizeChange {
    pub path: PathBuf,
    /// 0 when the item is new.
    pub before: u64,
    /// 0 when the item is gone.
    pub after: u64,
}

impl SizeChange {
    pub fn grew(&self) -> bool {
        self.after > self.before
    }

    pub fn amount(&self) -> u64 {
        self.after.abs_diff(self.before)
    }
}

impl SavedScan {
    /// A scan younger than this is shown as is; an older one is shown while it is refreshed.
    pub const FRESH_SECS: i64 = 24 * 3600;
    /// A scan must be this much older than the next one to become its baseline, so scanning
    /// twice in a row does not wipe the comparison.
    pub const BASELINE_MIN_AGE_SECS: i64 = 3600;

    /// Raise it when the scan recognizes more or less junk, so that older scans are refreshed.
    pub const JUNK_RULES: u32 = 1;

    /// Wraps a new report, choosing what to compare it to from the previous saved scan.
    pub fn new(report: ScanReport, scanned_unix: i64, previous: Option<Self>) -> Self {
        let baseline = previous.and_then(|p| {
            if scanned_unix - p.scanned_unix >= Self::BASELINE_MIN_AGE_SECS {
                Some(ScanBaseline {
                    scanned_unix: p.scanned_unix,
                    total_bytes: p.report.total_bytes,
                    children: p.report.children,
                })
            } else {
                p.baseline
            }
        });
        Self {
            scanned_unix,
            report,
            baseline,
            outdated: false,
            junk_rules: Self::JUNK_RULES,
        }
    }

    pub fn is_fresh(&self, now_unix: i64) -> bool {
        !self.outdated
            && self.junk_rules == Self::JUNK_RULES
            && (0..Self::FRESH_SECS).contains(&(now_unix - self.scanned_unix))
    }
}

impl ScanBaseline {
    /// Direct children that changed size, biggest change first.
    pub fn changes(&self, report: &ScanReport) -> Vec<SizeChange> {
        let mut before: HashMap<&Path, u64> = self
            .children
            .iter()
            .map(|c| (c.path.as_path(), c.bytes))
            .collect();
        let mut out: Vec<SizeChange> = report
            .children
            .iter()
            .map(|c| SizeChange {
                path: c.path.clone(),
                before: before.remove(c.path.as_path()).unwrap_or(0),
                after: c.bytes,
            })
            .collect();
        out.extend(before.into_iter().map(|(path, bytes)| SizeChange {
            path: path.to_path_buf(),
            before: bytes,
            after: 0,
        }));
        out.retain(|c| c.amount() > 0);
        out.sort_by(|a, b| {
            b.amount()
                .cmp(&a.amount())
                .then_with(|| a.path.cmp(&b.path))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(children: &[(&str, u64)]) -> ScanReport {
        ScanReport {
            total_bytes: children.iter().map(|c| c.1).sum(),
            children: children
                .iter()
                .map(|(p, bytes)| SizedPath {
                    path: p.into(),
                    bytes: *bytes,
                    is_file: false,
                })
                .collect(),
            ..ScanReport::default()
        }
    }

    #[test]
    fn changes_cover_growth_new_gone_and_skip_unchanged() {
        let old = SavedScan::new(
            report(&[("a", 10), ("b", 50), ("same", 7), ("gone", 5)]),
            0,
            None,
        );
        let new = SavedScan::new(
            report(&[("a", 110), ("b", 20), ("same", 7), ("new", 3)]),
            7200,
            Some(old),
        );
        let base = new.baseline.unwrap();
        assert_eq!((base.scanned_unix, base.total_bytes), (0, 72));
        let c = base.changes(&new.report);
        let got: Vec<_> = c
            .iter()
            .map(|c| (c.path.to_str().unwrap(), c.before, c.after, c.grew()))
            .collect();
        assert_eq!(
            got,
            [
                ("a", 10, 110, true),
                ("b", 50, 20, false),
                ("gone", 5, 0, false),
                ("new", 0, 3, true)
            ]
        );
    }

    #[test]
    fn a_quick_rescan_keeps_the_older_baseline() {
        let first = SavedScan::new(report(&[("a", 1)]), 0, None);
        let second = SavedScan::new(report(&[("a", 2)]), 4000, Some(first));
        let third = SavedScan::new(report(&[("a", 3)]), 4100, Some(second));
        assert_eq!(third.baseline.unwrap().scanned_unix, 0);
        let first = SavedScan::new(report(&[]), 0, None);
        assert_eq!(SavedScan::new(report(&[]), 10, Some(first)).baseline, None);
    }

    #[test]
    fn freshness_ignores_clocks_that_went_back() {
        let s = SavedScan::new(report(&[]), 1000, None);
        assert!(s.is_fresh(1000 + SavedScan::FRESH_SECS - 1));
        assert!(!s.is_fresh(1000 + SavedScan::FRESH_SECS));
        assert!(!s.is_fresh(500));
        let outdated = SavedScan {
            outdated: true,
            ..s
        };
        assert!(!outdated.is_fresh(1001));
        let older_version = SavedScan {
            outdated: false,
            junk_rules: 0,
            ..outdated
        };
        assert!(!older_version.is_fresh(1001));
    }
}
