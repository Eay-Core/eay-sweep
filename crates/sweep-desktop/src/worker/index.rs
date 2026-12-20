//! Background file indexing for Global Search (`Cmd+K`), `Largest files` text search,
//! and the Lightweight Storage Explorer.

use super::{Shared, Worker, lock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;
use sweep_domain::entities::file_index::FileIndex;
use sweep_infrastructure::indexer::build_index;

#[derive(Clone)]
pub enum IndexState {
    Idle,
    Running { started: Instant, entries: u64 },
    Ready(Arc<FileIndex>),
    Failed(String),
    Cancelled,
}

pub(super) struct IndexJob {
    pub(super) started: Instant,
    pub(super) progress: Arc<AtomicU64>,
    pub(super) cancel: Arc<AtomicBool>,
}

pub(super) enum IndexOutcome {
    Ready(Arc<FileIndex>),
    Failed(String),
    Cancelled,
}

impl Worker {
    /// Loads the last persisted [`FileIndex`] snapshot (if any) so `Cmd+K` search
    /// works immediately on app launch before the user re-indexes.
    pub fn init_index_cache(&self, path: Option<&Path>) {
        let Some(p) = path else {
            return;
        };
        let path_buf = p.to_path_buf();
        lock(&self.shared).index_cache_path = Some(path_buf.clone());
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let Ok(bytes) = std::fs::read(&path_buf) else {
                return;
            };
            let Ok(idx) = serde_json::from_slice::<FileIndex>(&bytes) else {
                return;
            };
            let root = idx.root.clone();
            let mut s = lock(&shared);
            s.index_results
                .entry(root)
                .or_insert_with(|| IndexOutcome::Ready(Arc::new(idx)));
        });
    }

    pub fn index_state(&self, root: &Path) -> IndexState {
        let s = lock(&self.shared);
        if let Some(job) = s.index_jobs.get(root) {
            return IndexState::Running {
                started: job.started,
                entries: job.progress.load(Ordering::Relaxed),
            };
        }
        match s.index_results.get(root) {
            Some(IndexOutcome::Ready(idx)) => IndexState::Ready(idx.clone()),
            Some(IndexOutcome::Failed(e)) => IndexState::Failed(e.clone()),
            Some(IndexOutcome::Cancelled) => IndexState::Cancelled,
            None => IndexState::Idle,
        }
    }

    /// Returns the best available index covering `target`: exact match for `target`,
    /// or any ready parent index whose root is an ancestor of `target`.
    pub fn index_covering(&self, target: &Path) -> Option<Arc<FileIndex>> {
        let s = lock(&self.shared);
        if let Some(IndexOutcome::Ready(idx)) = s.index_results.get(target) {
            return Some(idx.clone());
        }
        s.index_results
            .iter()
            .filter_map(|(root, outcome)| match outcome {
                IndexOutcome::Ready(idx) if target.starts_with(root) => {
                    Some((root.components().count(), idx.clone()))
                }
                _ => None,
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, idx)| idx)
    }

    /// Starts indexing `root` in the background unless already running (or force=false and ready).
    pub fn index_folder(&self, root: PathBuf, force: bool) {
        let progress = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut s = lock(&self.shared);
            if s.index_jobs.contains_key(&root) {
                return;
            }
            if !force && matches!(s.index_results.get(&root), Some(IndexOutcome::Ready(_))) {
                return;
            }
            s.index_jobs.insert(
                root.clone(),
                IndexJob {
                    started: Instant::now(),
                    progress: progress.clone(),
                    cancel: cancel.clone(),
                },
            );
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let outcome = match build_index(&root, &progress, &cancel) {
                Ok(idx) => {
                    let arc = Arc::new(idx);
                    // Persist latest snapshot in the background for instant launch search.
                    let cache_path = lock(&shared).index_cache_path.clone();
                    if let Some(cp) = cache_path {
                        let to_save = arc.clone();
                        std::thread::spawn(move || {
                            if let Some(parent) = cp.parent() {
                                let _ = std::fs::create_dir_all(parent);
                            }
                            if let Ok(json) = serde_json::to_vec(&*to_save) {
                                let _ = std::fs::write(&cp, json);
                            }
                        });
                    }
                    IndexOutcome::Ready(arc)
                }
                Err(_) if cancel.load(Ordering::Relaxed) => IndexOutcome::Cancelled,
                Err(e) => IndexOutcome::Failed(e.to_string()),
            };
            let mut s = lock(&shared);
            s.index_jobs.remove(&root);
            s.index_results.insert(root, outcome);
        });
    }

    pub fn cancel_index(&self, root: &Path) {
        if let Some(job) = lock(&self.shared).index_jobs.get(root) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// Removes trashed items (and their descendants) from every finished index.
pub(super) fn prune(s: &mut Shared, trashed: &HashSet<PathBuf>) {
    for outcome in s.index_results.values_mut() {
        if let IndexOutcome::Ready(idx) = outcome {
            *idx = Arc::new(idx.without_paths(trashed));
        }
    }
}
