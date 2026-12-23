//! File listings for the Smart File Filter: one background job per folder, like scans.

use super::{Shared, Worker, lock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;
use sweep_application::ports::{FileScannerPort, ScannedFile};
use sweep_application::use_cases::filter_files::MIN_SIZE;
use sweep_infrastructure::scanner::JwalkScanner;

/// What the filtered Largest files list shows for one folder.
#[derive(Clone)]
pub enum FilesState {
    Idle,
    Running {
        started: Instant,
        entries: u64,
    },
    /// Every file of at least [`MIN_SIZE`], largest first.
    Ready(Arc<Vec<ScannedFile>>),
    Failed(String),
    Cancelled,
}

pub(super) struct FilesJob {
    started: Instant,
    scanner: JwalkScanner,
}

impl FilesJob {
    pub(super) fn cancel(&self) {
        self.scanner.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) enum FilesOutcome {
    Ready(Arc<Vec<ScannedFile>>),
    Failed(String),
    Cancelled,
}

impl Worker {
    pub fn files_state(&self, root: &Path) -> FilesState {
        let s = lock(&self.shared);
        if let Some(job) = s.files_jobs.get(root) {
            return FilesState::Running {
                started: job.started,
                entries: job.scanner.progress.load(Ordering::Relaxed),
            };
        }
        match s.files_results.get(root) {
            Some(FilesOutcome::Ready(files)) => FilesState::Ready(files.clone()),
            Some(FilesOutcome::Failed(e)) => FilesState::Failed(e.clone()),
            Some(FilesOutcome::Cancelled) => FilesState::Cancelled,
            None => FilesState::Idle,
        }
    }

    /// Starts listing the big files under `root` unless that is running already.
    pub fn list_files(&self, root: PathBuf) {
        let scanner = JwalkScanner::new(self.exclusions());
        {
            let mut s = lock(&self.shared);
            if s.files_jobs.contains_key(&root) {
                return;
            }
            let job = FilesJob {
                started: Instant::now(),
                scanner: scanner.clone(),
            };
            s.files_jobs.insert(root.clone(), job);
        }
        self.spawn(move |worker| {
            let outcome = match scanner.list_files(&root, MIN_SIZE) {
                Ok(mut files) => {
                    files.sort_by_key(|f| std::cmp::Reverse(f.size));
                    FilesOutcome::Ready(Arc::new(files))
                }
                Err(_) if scanner.cancel.load(Ordering::Relaxed) => FilesOutcome::Cancelled,
                Err(e) => FilesOutcome::Failed(e.to_string()),
            };
            let mut s = lock(&worker.shared);
            s.files_jobs.remove(&root);
            s.files_results.insert(root, outcome);
        });
    }

    pub fn cancel_files(&self, root: &Path) {
        if let Some(job) = lock(&self.shared).files_jobs.get(root) {
            job.cancel();
        }
    }
}

/// Drops trashed files from every finished listing.
pub(super) fn prune(s: &mut Shared, trashed: &HashSet<PathBuf>) {
    for outcome in s.files_results.values_mut() {
        if let FilesOutcome::Ready(files) = outcome {
            *files = Arc::new(
                files
                    .iter()
                    .filter(|f| !trashed.contains(&f.path))
                    .cloned()
                    .collect(),
            );
        }
    }
}
