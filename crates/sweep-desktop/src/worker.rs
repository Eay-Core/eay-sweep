mod backup;
mod dialogs;
mod dupes;
mod exclude;
mod extras;
mod files;
#[cfg(test)]
mod flow_tests;
mod history;
mod index;
mod saved;
mod sizes;
mod updater;
mod wake;

pub use backup::BackupJobState;
pub use dialogs::FolderPurpose;
pub use dupes::DupState;
pub use extras::{AppsState, ClutterState, DeepState, PlanState, ReposState, SystemState};
pub use files::FilesState;
pub use index::IndexState;
pub use saved::Growth;
pub use sizes::SHOWN;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant, SystemTime};
use sweep_application::ports::{AppError, HistoryRepoPort};
use sweep_application::use_cases::analyze_disk::AnalyzeDiskUseCase;
use sweep_application::use_cases::clean_junk::{CleanJunkUseCase, TrashItem};
use sweep_domain::entities::history::CleanupRecord;
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;
use sweep_domain::value_objects::exclusions::Exclusions;
use sweep_infrastructure::hasher::CachedHasher;
use sweep_infrastructure::scan_store::ScanStore;
use sweep_infrastructure::scanner::JwalkScanner;
use sweep_infrastructure::trash_executor::{TrashExecutor, empty_trash};
pub use updater::APP_VERSION;

/// Result message of a clean, shown as a toast. `ok` is false when some items failed.
#[derive(Clone)]
pub struct Notice {
    pub title: &'static str,
    pub text: String,
    pub ok: bool,
}

/// Live throughput metrics sampled while a scan is running.
#[derive(Debug, Clone, Default)]
pub struct ScanStats {
    pub current_rate: f64,
    pub peak_rate: f64,
    /// The speed so far, as in [`ScanRun::speed`].
    pub speed: Vec<f32>,
}

/// How a finished scan went, kept so the Overview can show it after the live view is gone.
#[derive(Debug, Clone)]
pub struct ScanRun {
    pub entries: u64,
    pub elapsed: Duration,
    pub avg_rate: f64,
    pub peak_rate: f64,
    /// Entries/sec sampled about every 0.3 s while the scan was on screen (at most [`SPEED_SAMPLES`]).
    pub speed: Vec<f32>,
    /// The biggest items, in the places they had while the scan was on screen.
    pub folders: Vec<PathBuf>,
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
        /// See [`Worker::live_sizes`].
        shown: Vec<PathBuf>,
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
    index: index::IndexShared,
    /// Folders never scanned or cleaned. Replaced as a whole, so jobs can tell it changed.
    exclusions: Arc<Exclusions>,
    exclusions_file: exclude::ExclusionsFile,
    scan_store: Option<Arc<ScanStore>>,
    growth: HashMap<PathBuf, Arc<Growth>>,
    dialogs: dialogs::DialogShared,
    hash_cache_path: Option<PathBuf>,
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
    /// Not shown yet, oldest first.
    notices: Vec<Notice>,
    extras: extras::ExtrasShared,
}

/// Runs scans and cleans on background threads, any number at once, one per folder.
/// The UI never waits on it: it reads [`RootState`] snapshots each frame.
#[derive(Default, Clone)]
pub struct Worker {
    shared: Arc<Mutex<Shared>>,
    /// Where cleanups are recorded for Undo; `None` keeps history in memory only.
    history: Option<Arc<dyn HistoryRepoPort>>,
    wake: Arc<wake::Wake>,
    /// Duplicate-search hash cache: alive only while a search uses it.
    hasher: Arc<Mutex<Weak<CachedHasher>>>,
    /// Held while the index file is written or removed.
    index_file: Arc<Mutex<()>>,
}

/// Where a scan may take its report from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanMode {
    /// Always read the disk.
    Fresh,
    /// Show the saved report first and read the disk only when it is old or missing.
    PreferSaved,
    /// Like `PreferSaved`, but do nothing when there is no saved report.
    SavedOnly,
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
                    ..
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
                        peak_rate: *peak_rate,
                        speed: speed.points.clone(),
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

    /// Whether no background job runs.
    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        self.wake.active.load(Ordering::Relaxed) == 0
    }

    /// Shows finished results without reading the disk.
    #[cfg(test)]
    pub fn put(
        &self,
        report: ScanReport,
        run: ScanRun,
        index: sweep_domain::entities::file_index::FileIndex,
        dups: sweep_domain::entities::duplicates::DuplicateReport,
    ) {
        let mut s = lock(&self.shared);
        let root = report.root.clone();
        s.runs.insert(root.clone(), Arc::new(run));
        s.index.set(Some(Arc::new(index)));
        s.dup_results
            .insert(root.clone(), dupes::DupOutcome::Ready(Arc::new(dups)));
        s.results
            .insert(root, Outcome::Ready(Arc::new(report), SystemTime::now()));
    }

    /// Messages that came in since the last call, oldest first.
    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut lock(&self.shared).notices)
    }

    pub fn notify(&self, title: &'static str, text: String, ok: bool) {
        lock(&self.shared).notices.push(Notice { title, text, ok });
        self.wake.now();
    }

    pub fn set_notification_prefs(&self, on_scan: bool, on_clean: bool) {
        let mut s = lock(&self.shared);
        s.notify_on_scan = on_scan;
        s.notify_on_clean = on_clean;
    }

    /// Starts a background scan of `root` unless one is already running for it.
    pub fn scan(&self, root: PathBuf) {
        self.start_scan(root, ScanMode::Fresh);
    }

    /// Shows the saved report of `root` at once, then scans if it is missing or old.
    pub fn open(&self, root: PathBuf) {
        self.start_scan(root, ScanMode::PreferSaved);
    }

    /// Like [`Self::open`], but a folder that was never scanned stays unscanned.
    pub fn show_saved(&self, root: PathBuf) {
        self.start_scan(root, ScanMode::SavedOnly);
    }

    fn start_scan(&self, root: PathBuf, mode: ScanMode) {
        let scanner = JwalkScanner {
            subfolders: Some(<_>::default()),
            ..JwalkScanner::new(self.exclusions())
        };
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
                shown: Vec::new(),
            };
            s.jobs.insert(root.clone(), job);
        }
        self.spawn(move |worker| {
            if mode != ScanMode::Fresh {
                let saved = worker.show_saved_report(&root);
                let done = match saved {
                    Some(fresh) => fresh,
                    None => mode == ScanMode::SavedOnly,
                };
                if done {
                    lock(&worker.shared).jobs.remove(&root);
                    return;
                }
                worker.wake.now();
            }
            let outcome = run(analyze(&root, &scanner)).unwrap_or_else(|e| Err(e.to_string()));
            let current = Arc::ptr_eq(&worker.exclusions(), &scanner.exclusions);
            let outcome = outcome.map(|report| {
                if current {
                    let inside = scanner
                        .subfolders
                        .as_deref()
                        .map(|s| std::mem::take(&mut *lock(s)));
                    worker.save_report(report, inside.unwrap_or_default())
                } else {
                    (Arc::new(report), None)
                }
            });
            let mut s = lock(&worker.shared);
            let job = s.jobs.remove(&root);
            if !Arc::ptr_eq(&s.exclusions, &scanner.exclusions) {
                // The exclusion list changed meanwhile: this result no longer applies.
                drop(s);
                worker.scan(root);
                return;
            }
            let outcome = match outcome {
                Ok((report, growth)) => {
                    match growth {
                        Some(g) => s.growth.insert(root.clone(), g),
                        None => s.growth.remove(&root),
                    };
                    let mut quick = false;
                    if let Some(Job::Scanning {
                        started,
                        peak_rate,
                        speed,
                        shown: mut folders,
                        ..
                    }) = job
                    {
                        let entries = scanner.progress.load(Ordering::Relaxed);
                        let elapsed = started.elapsed();
                        quick = elapsed < Duration::from_secs(1);
                        let avg_rate = entries as f64 / elapsed.as_secs_f64().max(0.05);
                        let sizes: Vec<_> = report
                            .children
                            .iter()
                            .map(|c| (c.path.clone(), c.bytes))
                            .collect();
                        sizes::keep_places(&mut folders, &sizes, 100);
                        let run = ScanRun {
                            entries,
                            elapsed,
                            avg_rate,
                            // Short scans may finish before the first 0.3 s sample.
                            peak_rate: peak_rate.max(avg_rate),
                            speed: speed.finish(),
                            folders,
                        };
                        s.runs.insert(root.clone(), Arc::new(run));
                    }
                    // The Trash is read on its own when its page opens: nobody waits for it.
                    // Nor for a small folder that is read while it opens.
                    let unasked = quick && mode != ScanMode::Fresh;
                    if s.notify_on_scan && !unasked && crate::trash_dir().is_none_or(|t| t != root)
                    {
                        let label = root.file_name().map_or_else(
                            || root.display().to_string(),
                            |n| n.to_string_lossy().into_owned(),
                        );
                        s.notices.push(Notice {
                            title: "Scan complete",
                            text: format!(
                                "{label} · {} ({})",
                                format_bytes(report.total_bytes),
                                crate::view::plural(report.file_count, "file")
                            ),
                            ok: true,
                        });
                    }
                    Outcome::Ready(report, SystemTime::now())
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
        lock(&self.shared).index.jobs.len()
    }

    /// Cancels every running scan and file index job.
    pub fn cancel_all(&self) {
        let s = lock(&self.shared);
        for job in s.jobs.values() {
            if let Job::Scanning { scanner, .. } = job {
                scanner.cancel.store(true, Ordering::Relaxed);
            }
        }
        for job in s.index.jobs.values() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Trashes `items` (`noun` names one, for the toast), then rescans `root` so the report
    /// reflects the freed space. Duplicate results drop the trashed files.
    pub fn clean(&self, root: PathBuf, items: Vec<TrashItem>, noun: &'static str) {
        self.trash(root, None, items, noun);
    }

    /// Like [`Self::clean`] for an app and its `leftovers`, which stay when the app does.
    pub fn uninstall(&self, root: PathBuf, app: TrashItem, leftovers: Vec<TrashItem>) {
        self.trash(root, Some(app), leftovers, "item");
    }

    fn trash(
        &self,
        root: PathBuf,
        app: Option<TrashItem>,
        items: Vec<TrashItem>,
        noun: &'static str,
    ) {
        {
            let mut s = lock(&self.shared);
            if s.jobs.contains_key(&root) {
                s.notices.push(Notice {
                    title: "Nothing was moved",
                    text: "A scan is still running. Try again when it is done.".into(),
                    ok: false,
                });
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
        self.spawn(move |worker| {
            let result = run(async {
                let clean = CleanJunkUseCase::new(Arc::new(worker.trash_executor()));
                match &app {
                    // Already gone when the user moved it in the Finder.
                    Some(app) if app.path.symlink_metadata().is_ok() => {
                        let out = clean
                            .uninstall(app, &items)
                            .await
                            .map_err(|e| e.to_string())?;
                        match out.failed.first() {
                            Some((_, e)) if out.trashed.is_empty() => {
                                let hint = if cfg!(target_os = "macos") {
                                    " Try moving it to the Trash in the Finder, which can ask for \
                                     your password, then press Remove here again for the rest."
                                } else {
                                    ""
                                };
                                Err(format!(
                                    "The app could not be moved, so its data was kept.{hint} ({e})"
                                ))
                            }
                            _ => Ok(out),
                        }
                    }
                    _ => clean.execute(&items).await.map_err(|e| e.to_string()),
                }
            });
            let result = result.and_then(|r| r);
            if let Ok(out) = &result
                && !out.trashed.is_empty()
            {
                let record = CleanupRecord::new(root.clone(), noun, out.trashed.clone());
                lock(&worker.shared).records.push(record);
                worker.save_history();
                let trashed = out.trashed.iter().map(|t| t.original.clone()).collect();
                worker.files_removed(&trashed);
            }
            let mut s = lock(&worker.shared);
            s.jobs.remove(&root);
            if app.is_some() {
                extras::prune_apps(&mut s, &HashSet::new());
            }
            let show_clean_notice = match &result {
                Ok(out) => s.notify_on_clean || !out.failed.is_empty(),
                Err(_) => true,
            };
            if show_clean_notice {
                s.notices.push(match result {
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
                        title: "Nothing was moved",
                        text: e,
                        ok: false,
                    },
                });
            }
            drop(s);
            worker.scan(root);
        });
    }

    /// After files left `paths`: drops them from every listing and the file index, and marks
    /// the saved scans around them as outdated.
    fn files_removed(&self, paths: &HashSet<PathBuf>) {
        {
            let mut s = lock(&self.shared);
            dupes::prune(&mut s, paths);
            files::prune(&mut s, paths);
            extras::prune_apps(&mut s, paths);
        }
        self.prune_index(paths);
        self.mark_saved_outdated(paths);
    }

    /// Moves to the Trash, refusing anything on the exclusion list as it is now.
    fn trash_executor(&self) -> TrashExecutor {
        TrashExecutor {
            exclusions: (*self.exclusions()).clone(),
        }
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
        self.spawn(move |worker| {
            let result = empty_trash();
            let mut s = lock(&worker.shared);
            s.jobs.remove(&trash);
            s.notices.push(match result {
                Ok(()) => Notice {
                    title: "Trash emptied",
                    text: "The space is free on disk now.".into(),
                    ok: true,
                },
                Err(e) => Notice {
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
