//! Duplicate searches: one background job per folder, like scans.

use super::{Shared, Worker, lock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use sweep_application::use_cases::find_duplicates::{
    DupProgress, FindDuplicatesUseCase, STAGE_LIST,
};
use sweep_domain::entities::duplicates::DuplicateReport;
use sweep_infrastructure::hasher::CachedHasher;
use sweep_infrastructure::scanner::JwalkScanner;

/// What the Duplicates page shows for one folder.
#[derive(Clone)]
pub enum DupState {
    Idle,
    /// `stage` is a `find_duplicates::STAGE_*`. While listing, `done` counts entries seen.
    Running {
        started: Instant,
        stage: u8,
        done: u64,
        total: u64,
    },
    Ready(Arc<DuplicateReport>),
    Failed(String),
    Cancelled,
}

pub(super) struct DupJob {
    started: Instant,
    scanner: JwalkScanner,
    progress: Arc<DupProgress>,
}

impl DupJob {
    pub(super) fn cancel(&self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) enum DupOutcome {
    Ready(Arc<DuplicateReport>),
    Failed(String),
    Cancelled,
}

impl Worker {
    pub fn dup_state(&self, root: &Path) -> DupState {
        let s = lock(&self.shared);
        if let Some(job) = s.dup_jobs.get(root) {
            let stage = job.progress.stage.load(Ordering::Relaxed);
            let (done, total) = if stage == STAGE_LIST {
                (job.scanner.progress.load(Ordering::Relaxed), 0)
            } else {
                (
                    job.progress.done.load(Ordering::Relaxed),
                    job.progress.total.load(Ordering::Relaxed),
                )
            };
            return DupState::Running {
                started: job.started,
                stage,
                done,
                total,
            };
        }
        match s.dup_results.get(root) {
            Some(DupOutcome::Ready(report)) => DupState::Ready(report.clone()),
            Some(DupOutcome::Failed(e)) => DupState::Failed(e.clone()),
            Some(DupOutcome::Cancelled) => DupState::Cancelled,
            None => DupState::Idle,
        }
    }

    /// Number of duplicate searches and file listings in progress.
    pub fn dup_running(&self) -> usize {
        let s = lock(&self.shared);
        s.dup_jobs.len() + s.files_jobs.len()
    }

    /// Where hashes are kept between searches.
    pub fn init_hash_cache(&self, path: Option<PathBuf>) {
        lock(&self.shared).hash_cache_path = path;
    }

    /// The hash cache, read from disk by the first search and freed after the last one.
    fn hasher(&self) -> Arc<CachedHasher> {
        let path = lock(&self.shared).hash_cache_path.clone();
        let mut slot = lock(&self.hasher);
        slot.upgrade().unwrap_or_else(|| {
            let hasher = Arc::new(CachedHasher::load(path));
            *slot = Arc::downgrade(&hasher);
            hasher
        })
    }

    /// Starts a background search for duplicates of at least `min_size` bytes under `root`.
    pub fn find_duplicates(&self, root: PathBuf, min_size: u64) {
        let scanner = JwalkScanner::new(self.exclusions());
        let progress = Arc::new(DupProgress {
            cancel: scanner.cancel.clone(),
            ..Default::default()
        });
        {
            let mut s = lock(&self.shared);
            if s.dup_jobs.contains_key(&root) {
                return;
            }
            let job = DupJob {
                started: Instant::now(),
                scanner: scanner.clone(),
                progress: progress.clone(),
            };
            s.dup_jobs.insert(root.clone(), job);
        }
        self.spawn(move |worker| {
            let hasher = worker.hasher();
            let uc = FindDuplicatesUseCase::new(Arc::new(scanner), hasher.clone());
            let result = uc.find(&root, min_size, &progress);
            // Best effort: losing the cache only makes the next search slower.
            let _ = hasher.save();
            let outcome = match result {
                Ok(r) => DupOutcome::Ready(Arc::new(r)),
                Err(_) if progress.cancel.load(Ordering::Relaxed) => DupOutcome::Cancelled,
                Err(e) => DupOutcome::Failed(e.to_string()),
            };
            let mut s = lock(&worker.shared);
            s.dup_jobs.remove(&root);
            s.dup_results.insert(root, outcome);
        });
    }

    pub fn cancel_duplicates(&self, root: &Path) {
        if let Some(job) = lock(&self.shared).dup_jobs.get(root) {
            job.cancel();
        }
    }
}

/// Drops trashed files from every finished duplicate report.
pub(super) fn prune(s: &mut Shared, trashed: &HashSet<PathBuf>) {
    for outcome in s.dup_results.values_mut() {
        if let DupOutcome::Ready(report) = outcome {
            *report = Arc::new(report.without(trashed));
        }
    }
}
