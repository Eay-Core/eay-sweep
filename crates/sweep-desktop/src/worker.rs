mod backup;
mod dupes;
mod extras;
mod files;
mod history;
mod index;
mod updater;

pub use backup::BackupJobState;
pub use dupes::DupState;
pub use extras::{AppsState, ClutterState, DeepState, PlanState, ReposState, SystemState};
pub use files::FilesState;
pub use index::IndexState;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};
use sweep_application::ports::{AppError, HistoryRepoPort};
use sweep_application::use_cases::analyze_disk::AnalyzeDiskUseCase;
use sweep_application::use_cases::clean_junk::{CleanJunkUseCase, TrashItem};
use sweep_domain::entities::history::CleanupRecord;
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;
use sweep_infrastructure::scanner::JwalkScanner;
use sweep_infrastructure::trash_executor::{TrashExecutor, empty_trash};
pub use updater::APP_VERSION;

/// Result message of a clean, shown as a toast. `ok` is false when some items failed.
#[derive(Clone)]
pub struct Notice {
    pub id: u64,
    pub title: &'static str,
    pub text: String,
    pub ok: bool,
}

/// Live throughput metrics sampled while a scan is running.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScanStats {
    pub current_rate: f64,
    pub avg_rate: f64,
    pub peak_rate: f64,
}

/// How a finished scan went, kept so the Overview can show it after the live view is gone.
#[derive(Debug, Clone)]
pub struct ScanRun {
    pub entries: u64,
    pub elapsed: std::time::Duration,
    pub avg_rate: f64,
    pub peak_rate: f64,
    /// Entries/sec sampled about every 0.3 s while the scan was on screen (at most [`SPEED_SAMPLES`]).
    pub speed: Vec<f32>,
}

/// Cap on [`ScanRun::speed`]; older samples are merged pairwise when it fills up.
pub const SPEED_SAMPLES: usize = 120;

/// A speed curve of at most [`SPEED_SAMPLES`] points, each averaging the same number of raw
/// samples: when full, neighbours merge and the bucket size doubles, so it spans the whole scan.
#[derive(Default)]
struct SpeedSeries {
    points: Vec<f32>,
    /// Raw samples per point.
    stride: usize,
    acc: f32,
    n: usize,
}

impl SpeedSeries {
    fn push(&mut self, v: f32) {
        self.stride = self.stride.max(1);
        self.acc += v;
        self.n += 1;
        if self.n < self.stride {
            return;
        }
        if self.points.len() >= SPEED_SAMPLES {
            self.points = self
                .points
                .chunks(2)
                .map(|c| c.iter().sum::<f32>() / c.len() as f32)
                .collect();
            self.stride *= 2;
            if self.n < self.stride {
                return; // keep filling the now larger bucket
            }
        }
        self.points.push(self.acc / self.n as f32);
        self.acc = 0.0;
        self.n = 0;
    }

    /// The curve including the partly filled last bucket.
    fn finish(mut self) -> Vec<f32> {
        if self.n > 0 {
            self.points.push(self.acc / self.n as f32);
        }
        self.points
    }
}

/// What the UI shows for one folder. A snapshot: holding it never blocks the worker.
#[derive(Clone)]
pub enum RootState {
    Idle,
    Scanning {
        started: Instant,
        entries: u64,
        stats: ScanStats,
    },
    Cleaning {
        started: Instant,
    },
    /// `rescanning` is the live entry count while a fresh scan of this folder runs.
    Ready {
        report: Arc<ScanReport>,
        scanned_at: SystemTime,
        rescanning: Option<u64>,
    },
    Failed(String),
    Cancelled,
}

enum Job {
    Scanning {
        started: Instant,
        scanner: JwalkScanner,
        last_sample_at: Instant,
        last_sample_entries: u64,
        current_rate: f64,
        peak_rate: f64,
        speed: SpeedSeries,
    },
    Cleaning {
        started: Instant,
    },
}

enum Outcome {
    Ready(Arc<ScanReport>, SystemTime),
    Failed(String),
    Cancelled,
}

#[derive(Default)]
struct Shared {
    jobs: HashMap<PathBuf, Job>,
    results: HashMap<PathBuf, Outcome>,
    runs: HashMap<PathBuf, Arc<ScanRun>>,
    dup_jobs: HashMap<PathBuf, dupes::DupJob>,
    dup_results: HashMap<PathBuf, dupes::DupOutcome>,
    files_jobs: HashMap<PathBuf, files::FilesJob>,
    files_results: HashMap<PathBuf, files::FilesOutcome>,
    index_jobs: HashMap<PathBuf, index::IndexJob>,
    index_results: HashMap<PathBuf, index::IndexOutcome>,
    index_cache_path: Option<PathBuf>,
    /// Duplicate-search hash cache, shared by every search.
    hasher: Option<Arc<sweep_infrastructure::hasher::CachedHasher>>,
    update_status: sweep_domain::entities::updater::UpdateStatus,
    update_dismissed: bool,
    notify_on_scan: bool,
    notify_on_clean: bool,
    backup_targets_path: Option<PathBuf>,
    backup_history_path: Option<PathBuf>,
    backup_targets: Vec<sweep_domain::entities::backup::BackupTargetConfig>,
    backup_history: Vec<sweep_domain::entities::backup::BackupRecord>,
    backup_state: backup::BackupJobState,
    rclone_remotes: Vec<String>,
    /// Executed cleanups, oldest first (mirrors the history file).
    records: Vec<CleanupRecord>,
    notice: Option<Notice>,
    extras: extras::ExtrasShared,
}

/// Runs scans and cleans on background threads, any number at once, one per folder.
/// The UI never waits on it: it reads [`RootState`] snapshots each frame.
#[derive(Default, Clone)]
pub struct Worker {
    shared: Arc<Mutex<Shared>>,
    /// Where cleanups are recorded for Undo; `None` keeps history in memory only.
    history: Option<Arc<dyn HistoryRepoPort>>,
}

impl Worker {
    pub fn state(&self, root: &Path) -> RootState {
        let mut s = lock(&self.shared);
        let ready = match s.results.get(root) {
            Some(Outcome::Ready(report, at)) => Some((report.clone(), *at)),
            _ => None,
        };
        match (s.jobs.get_mut(root), ready) {
            (Some(Job::Cleaning { started }), _) => RootState::Cleaning { started: *started },
            (Some(Job::Scanning { scanner, .. }), Some((report, scanned_at))) => RootState::Ready {
                report,
                scanned_at,
                rescanning: Some(scanner.progress.load(Ordering::Relaxed)),
            },
            (
                Some(Job::Scanning {
                    started,
                    scanner,
                    last_sample_at,
                    last_sample_entries,
                    current_rate,
                    peak_rate,
                    speed,
                }),
                None,
            ) => {
                let entries = scanner.progress.load(Ordering::Relaxed);
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let avg_rate = entries as f64 / elapsed;
                let dt = last_sample_at.elapsed().as_secs_f64();
                if dt >= 0.3 {
                    let delta = entries.saturating_sub(*last_sample_entries);
                    *current_rate = delta as f64 / dt;
                    *last_sample_at = Instant::now();
                    *last_sample_entries = entries;
                    speed.push(*current_rate as f32);
                    if *current_rate > *peak_rate {
                        *peak_rate = *current_rate;
                    }
                } else if avg_rate > *peak_rate && elapsed >= 0.2 {
                    *peak_rate = avg_rate;
                }
                RootState::Scanning {
                    started: *started,
                    entries,
                    stats: ScanStats {
                        current_rate: *current_rate,
                        avg_rate,
                        peak_rate: *peak_rate,
                    },
                }
            }
            (None, Some((report, scanned_at))) => RootState::Ready {
                report,
                scanned_at,
                rescanning: None,
            },
            (None, None) => match s.results.get(root) {
                Some(Outcome::Failed(e)) => RootState::Failed(e.clone()),
                Some(Outcome::Cancelled) => RootState::Cancelled,
                _ => RootState::Idle,
            },
        }
    }

    /// Folders with a scan or clean in progress.
    pub fn running(&self) -> Vec<PathBuf> {
        lock(&self.shared).jobs.keys().cloned().collect()
    }

    /// Stats of the last finished scan of `root`, if one finished this session.
    pub fn last_run(&self, root: &Path) -> Option<Arc<ScanRun>> {
        lock(&self.shared).runs.get(root).cloned()
    }

    pub fn has_result(&self, root: &Path) -> bool {
        matches!(
            lock(&self.shared).results.get(root),
            Some(Outcome::Ready(..))
        )
    }

    pub fn notice(&self) -> Option<Notice> {
        lock(&self.shared).notice.clone()
    }

    pub fn notify(&self, title: &'static str, text: String, ok: bool) {
        let mut s = lock(&self.shared);
        let id = s.notice.as_ref().map_or(1, |n| n.id + 1);
        s.notice = Some(Notice {
            id,
            title,
            text,
            ok,
        });
    }

    pub fn set_notification_prefs(&self, on_scan: bool, on_clean: bool) {
        let mut s = lock(&self.shared);
        s.notify_on_scan = on_scan;
        s.notify_on_clean = on_clean;
    }

    /// Starts a background scan of `root` unless one is already running for it.
    pub fn scan(&self, root: PathBuf) {
        let scanner = JwalkScanner::default();
        {
            let mut s = lock(&self.shared);
            if s.jobs.contains_key(&root) {
                return;
            }
            let now = Instant::now();
            let job = Job::Scanning {
                started: now,
                scanner: scanner.clone(),
                last_sample_at: now,
                last_sample_entries: 0,
                current_rate: 0.0,
                peak_rate: 0.0,
                speed: SpeedSeries::default(),
            };
            s.jobs.insert(root.clone(), job);
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let outcome = run(analyze(&root, &scanner)).unwrap_or_else(|e| Err(e.to_string()));
            let mut s = lock(&shared);
            let job = s.jobs.remove(&root);
            let outcome = match outcome {
                Ok(report) => {
                    if let Some(Job::Scanning {
                        started,
                        peak_rate,
                        speed,
                        ..
                    }) = job
                    {
                        let entries = scanner.progress.load(Ordering::Relaxed);
                        let elapsed = started.elapsed();
                        let avg_rate = entries as f64 / elapsed.as_secs_f64().max(0.05);
                        let run = ScanRun {
                            entries,
                            elapsed,
                            avg_rate,
                            // Short scans may finish before the first 0.3 s sample.
                            peak_rate: peak_rate.max(avg_rate),
                            speed: speed.finish(),
                        };
                        s.runs.insert(root.clone(), Arc::new(run));
                    }
                    if s.notify_on_scan {
                        let id = s.notice.as_ref().map_or(1, |n| n.id + 1);
                        let label = root.file_name().map_or_else(
                            || root.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        s.notice = Some(Notice {
                            id,
                            title: "Scan complete",
                            text: format!(
                                "{label} · {} ({} files)",
                                format_bytes(report.total_bytes),
                                report.file_count
                            ),
                            ok: true,
                        });
                    }
                    Outcome::Ready(Arc::new(report), SystemTime::now())
                }
                // A cancelled rescan keeps the previous report.
                Err(_) if scanner.cancel.load(Ordering::Relaxed) => match s.results.remove(&root) {
                    Some(prev @ Outcome::Ready(..)) => prev,
                    _ => Outcome::Cancelled,
                },
                Err(e) => Outcome::Failed(e),
            };
            s.results.insert(root, outcome);
        });
    }

    /// Stops the scan (and any background file index) running for `root`.
    pub fn cancel(&self, root: &Path) {
        if let Some(Job::Scanning { scanner, .. }) = lock(&self.shared).jobs.get(root) {
            scanner.cancel.store(true, Ordering::Relaxed);
        }
        self.cancel_index(root);
    }

    pub fn index_running(&self) -> usize {
        lock(&self.shared).index_jobs.len()
    }

    /// Cancels every running scan and file index job.
    pub fn cancel_all(&self) {
        let s = lock(&self.shared);
        for job in s.jobs.values() {
            if let Job::Scanning { scanner, .. } = job {
                scanner.cancel.store(true, Ordering::Relaxed);
            }
        }
        for job in s.index_jobs.values() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Trashes `items` (`noun` names one, for the toast), then rescans `root` so the report
    /// reflects the freed space. Duplicate results drop the trashed files.
    pub fn clean(&self, root: PathBuf, items: Vec<TrashItem>, noun: &'static str) {
        {
            let mut s = lock(&self.shared);
            if s.jobs.contains_key(&root) {
                return;
            }
            // Sizes change for the cleaned folder, everything above it and everything inside it.
            s.results
                .retain(|k, _| !(k.starts_with(&root) || root.starts_with(k)));
            s.jobs.insert(
                root.clone(),
                Job::Cleaning {
                    started: Instant::now(),
                },
            );
        }
        let shared = self.shared.clone();
        let worker = self.clone();
        std::thread::spawn(move || {
            let result = run(async {
                CleanJunkUseCase::new(Arc::new(TrashExecutor))
                    .execute(&items)
                    .await
                    .map_err(|e| e.to_string())
            });
            let mut s = lock(&shared);
            s.jobs.remove(&root);
            let id = s.notice.as_ref().map_or(1, |n| n.id + 1);
            let result = result.and_then(|r| r);
            if let Ok(out) = &result
                && !out.trashed.is_empty()
            {
                let trashed = out.trashed.iter().map(|t| t.original.clone()).collect();
                dupes::prune(&mut s, &trashed);
                files::prune(&mut s, &trashed);
                index::prune(&mut s, &trashed);
                let record = CleanupRecord::new(root.clone(), noun, out.trashed.clone());
                s.records.push(record);
            }
            let show_clean_notice = match &result {
                Ok(out) => s.notify_on_clean || !out.failed.is_empty(),
                Err(_) => true,
            };
            if show_clean_notice {
                s.notice = Some(match result {
                    Ok(out) => {
                        let n = out.trashed.len();
                        let mut text = format!(
                            "Moved {n} {noun}{} to Trash, freed {}.",
                            if n == 1 { "" } else { "s" },
                            format_bytes(out.reclaimed_bytes)
                        );
                        if let Some((path, err)) = out.failed.first() {
                            text += &format!(
                                " {} failed (e.g. {}: {err}).",
                                out.failed.len(),
                                path.display()
                            );
                        }
                        text += " Empty the Trash to free the space on disk.";
                        Notice {
                            id,
                            title: if out.failed.is_empty() {
                                "Moved to Trash"
                            } else {
                                "Moved with errors"
                            },
                            text,
                            ok: out.failed.is_empty(),
                        }
                    }
                    Err(e) => Notice {
                        id,
                        title: "Nothing was moved",
                        text: e,
                        ok: false,
                    },
                });
            }
            drop(s);
            worker.save_history();
            worker.scan(root);
        });
    }
}

impl Worker {
    /// Permanently empties the Trash (Finder on macOS, the OS API elsewhere), then rescans `trash` (when readable) and
    /// drops cached reports of folders that contain it.
    pub fn empty_trash(&self, trash: PathBuf) {
        {
            let mut s = lock(&self.shared);
            if s.jobs.contains_key(&trash) {
                return;
            }
            // Windows' Recycle Bin spans every drive, so every cached report may be stale.
            s.results
                .retain(|k, _| !cfg!(windows) && !trash.starts_with(k));
            s.jobs.insert(
                trash.clone(),
                Job::Cleaning {
                    started: Instant::now(),
                },
            );
        }
        let shared = self.shared.clone();
        let worker = self.clone();
        std::thread::spawn(move || {
            let result = empty_trash();
            let mut s = lock(&shared);
            s.jobs.remove(&trash);
            let id = s.notice.as_ref().map_or(1, |n| n.id + 1);
            s.notice = Some(match result {
                Ok(()) => Notice {
                    id,
                    title: "Trash emptied",
                    text: "The space is free on disk now.".into(),
                    ok: true,
                },
                Err(e) => Notice {
                    id,
                    title: "Could not empty the Trash",
                    text: e.to_string(),
                    ok: false,
                },
            });
            drop(s);
            worker.scan(trash);
        });
    }
}

async fn analyze(root: &Path, scanner: &JwalkScanner) -> Result<ScanReport, String> {
    #[cfg(windows)]
    if root == Path::new(crate::RECYCLE_BIN) {
        return sweep_infrastructure::trash_executor::recycle_bin_report(root)
            .map_err(|e| e.to_string());
    }
    AnalyzeDiskUseCase::new(Arc::new(scanner.clone()))
        .analyze(root)
        .await
        .map_err(|e: AppError| e.to_string())
}

/// Runs a future on a fresh current-thread runtime (each job has its own thread).
fn run<T>(f: impl std::future::Future<Output = T>) -> Result<T, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    Ok(rt.block_on(f))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_samples_stay_capped_and_span_the_whole_scan() {
        let mut s = SpeedSeries::default();
        for i in 0..1000 {
            s.push(i as f32);
        }
        let v = s.finish();
        assert!(v.len() <= SPEED_SAMPLES + 1);
        assert!(v.len() > SPEED_SAMPLES / 2);
        // Early samples merged, not dropped: the series still starts near 0 and ends near 999.
        assert!(v[0] < 20.0, "{}", v[0]);
        assert!(*v.last().unwrap() > 980.0, "{}", v.last().unwrap());
    }

    fn wait_idle(w: &Worker) {
        for _ in 0..500 {
            if w.running().is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("worker did not finish");
    }

    #[test]
    fn scans_run_in_background_per_folder() {
        let base = std::env::temp_dir().join(format!("sweep-worker-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("f.txt"), [1u8; 10]).unwrap();

        let w = Worker::default();
        w.scan(a.clone());
        w.scan(b.clone());
        w.scan(a.clone()); // already running: ignored
        wait_idle(&w);
        std::fs::remove_dir_all(&base).unwrap();

        assert!(
            matches!(w.state(&a), RootState::Ready { ref report, .. } if report.file_count == 1)
        );
        assert!(
            matches!(w.state(&b), RootState::Ready { ref report, .. } if report.file_count == 0)
        );
        assert!(matches!(w.state(&base), RootState::Idle));
    }

    #[test]
    fn finds_duplicates_in_background() {
        let base = std::env::temp_dir().join(format!("sweep-dupes-{}", std::process::id()));
        std::fs::create_dir_all(base.join("sub/node_modules")).unwrap();
        let data = vec![3u8; 20_000];
        for p in ["a.bin", "sub/b.bin", "sub/node_modules/c.bin"] {
            std::fs::write(base.join(p), &data).unwrap();
        }
        std::fs::write(base.join("other.bin"), vec![4u8; 20_000]).unwrap();

        let w = Worker::default();
        w.find_duplicates(base.clone(), 1000);
        for _ in 0..500 {
            if w.dup_running() == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::remove_dir_all(&base).unwrap();
        let DupState::Ready(r) = w.dup_state(&base) else {
            panic!("search did not finish");
        };
        // node_modules is skipped, other.bin differs: one pair is left.
        assert_eq!(r.groups.len(), 1);
        assert_eq!(r.groups[0].files.len(), 2);
        assert_eq!(r.files_compared, 3);
    }
}
