//! The file index behind Global Search (`Cmd/Ctrl+K`), `Largest files` text search and the
//! Storage Explorer. One index is in memory at a time, and only while something uses it.

use super::{Worker, lock};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use sweep_domain::entities::file_index::FileIndex;
use sweep_infrastructure::index_store::{load_index, save_index};
use sweep_infrastructure::indexer::build_index;

/// An index nobody looked at for this long is freed; it is read back from disk when needed.
const KEEP_UNUSED: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub enum IndexState {
    Idle,
    Running { started: Instant, entries: u64 },
    Ready(Arc<FileIndex>),
    Failed(String),
    Cancelled,
}

pub(super) struct IndexJob {
    started: Instant,
    progress: Arc<AtomicU64>,
    pub(super) cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct IndexShared {
    pub(super) jobs: HashMap<PathBuf, IndexJob>,
    current: Option<Arc<FileIndex>>,
    /// Counts changes of `current`, so cached search results know when to refresh.
    version: u64,
    /// Why the last attempt for a folder gave no index; `None` when it was cancelled.
    failures: HashMap<PathBuf, Option<String>>,
    cache_path: Option<PathBuf>,
    in_use: bool,
    pub(super) last_used: Option<Instant>,
}

impl IndexShared {
    pub(super) fn set(&mut self, index: Option<Arc<FileIndex>>) {
        self.current = index;
        self.version += 1;
        self.last_used = Some(Instant::now());
    }

    fn covering(&self, target: &Path) -> Option<&Arc<FileIndex>> {
        self.current
            .as_ref()
            .filter(|i| target.starts_with(i.root()))
    }
}

impl Worker {
    /// Where the index is kept between runs.
    pub fn init_index_cache(&self, path: Option<PathBuf>) {
        lock(&self.shared).index.cache_path = path;
    }

    pub fn index_state(&self, root: &Path) -> IndexState {
        let s = lock(&self.shared);
        if let Some(job) = s
            .index
            .jobs
            .iter()
            .find_map(|(k, job)| root.starts_with(k).then_some(job))
        {
            return IndexState::Running {
                started: job.started,
                entries: job.progress.load(Ordering::Relaxed),
            };
        }
        if let Some(index) = s.index.covering(root) {
            return IndexState::Ready(index.clone());
        }
        match s.index.failures.get(root) {
            Some(Some(e)) => IndexState::Failed(e.clone()),
            Some(None) => IndexState::Cancelled,
            None => IndexState::Idle,
        }
    }

    /// The index in memory, if `target` is inside the folder it describes.
    pub fn index_covering(&self, target: &Path) -> Option<Arc<FileIndex>> {
        lock(&self.shared).index.covering(target).cloned()
    }

    /// Changes whenever [`Self::index_covering`] may answer differently.
    pub fn index_version(&self) -> u64 {
        lock(&self.shared).index.version
    }

    /// Tells the worker whether the UI needs the index right now.
    pub fn set_index_in_use(&self, in_use: bool) {
        let index = &mut lock(&self.shared).index;
        if index.in_use && !in_use {
            index.last_used = Some(Instant::now());
        }
        index.in_use = in_use;
    }

    pub(super) fn release_unused_index(&self) {
        let mut s = lock(&self.shared);
        let index = &mut s.index;
        let unused = !index.in_use && index.last_used.is_none_or(|t| t.elapsed() >= KEEP_UNUSED);
        if index.current.is_some() && unused {
            index.set(None);
        }
    }

    /// Makes an index covering `root` available in the background: from disk if one is saved,
    /// else by reading the folder. `force` always reads the folder.
    pub fn index_folder(&self, root: PathBuf, force: bool) {
        let mut root = root;
        let progress = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let cache_path = {
            let mut s = lock(&self.shared);
            if s.index.jobs.keys().any(|k| root.starts_with(k)) {
                return;
            }
            if let Some(index) = s.index.covering(&root) {
                if !force {
                    return;
                }
                // Refresh the wider index rather than shrink it to this folder, unless it is
                // capped: then a narrower one lists more.
                if !index.truncated() {
                    root = index.root().to_path_buf();
                }
            }
            s.index.failures.remove(&root);
            let job = IndexJob {
                started: Instant::now(),
                progress: progress.clone(),
                cancel: cancel.clone(),
            };
            s.index.jobs.insert(root.clone(), job);
            s.index.cache_path.clone().filter(|_| !force)
        };
        self.spawn(move |worker| {
            let exclusions = worker.exclusions();
            let saved = cache_path.and_then(|p| load_index(&p, &root));
            let from_disk = saved.is_some();
            let result = match saved {
                Some(index) => Ok(index),
                None => build_index(&root, &exclusions, &progress, &cancel),
            };
            let mut s = lock(&worker.shared);
            s.index.jobs.remove(&root);
            if !Arc::ptr_eq(&s.exclusions, &exclusions) {
                // Made with an exclusion list that no longer applies.
                drop(s);
                worker.index_folder(root, true);
                return;
            }
            match result {
                Ok(index) => {
                    let index = Arc::new(index);
                    s.index.set(Some(index.clone()));
                    drop(s);
                    if !from_disk {
                        worker.save_index(&index);
                    }
                }
                Err(e) => {
                    let why = (!cancel.load(Ordering::Relaxed)).then(|| e.to_string());
                    s.index.failures.insert(root, why);
                }
            }
        });
    }

    pub fn cancel_index(&self, root: &Path) {
        for (key, job) in &lock(&self.shared).index.jobs {
            if root.starts_with(key) {
                job.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Writes `index` out unless a newer one took its place. Best effort: without the file the
    /// folder is read again next time.
    fn save_index(&self, index: &Arc<FileIndex>) {
        let _writing = lock(&self.index_file);
        let path = {
            let s = lock(&self.shared);
            let replaced = s
                .index
                .current
                .as_ref()
                .is_some_and(|c| !Arc::ptr_eq(c, index));
            if replaced {
                return;
            }
            s.index.cache_path.clone()
        };
        let Some(path) = path else { return };
        match save_index(&path, index) {
            // The JSON cache of versions up to 0.3.0, many times larger.
            Ok(()) => drop(std::fs::remove_file(path.with_extension("json"))),
            Err(e) => eprintln!("eay-sweep: file index not saved: {e}"),
        }
    }

    /// Removes trashed items (and what they contained) from the index, in memory and on disk.
    pub(super) fn prune_index(&self, trashed: &HashSet<PathBuf>) {
        let Some(index) = self.index_with(trashed) else {
            return;
        };
        let pruned = Arc::new(index.without_paths(trashed));
        {
            let mut s = lock(&self.shared);
            if let Some(current) = &s.index.current {
                if !Arc::ptr_eq(current, &index) {
                    return; // a newer index replaced it meanwhile
                }
                s.index.set(Some(pruned.clone()));
            }
        }
        self.save_index(&pruned);
    }

    /// Drops the index if it describes any of `paths`; it is built again when needed.
    pub(super) fn forget_index(&self, paths: &HashSet<PathBuf>) {
        if self.index_with(paths).is_some() {
            self.drop_index();
        }
    }

    /// Drops the index in memory and its file.
    pub(super) fn drop_index(&self) {
        let _writing = lock(&self.index_file);
        let path = {
            let mut s = lock(&self.shared);
            s.index.set(None);
            s.index.failures.clear();
            s.index.cache_path.clone()
        };
        if let Some(path) = path {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The index in memory, or else the saved one, if it covers any of `paths`.
    fn index_with(&self, paths: &HashSet<PathBuf>) -> Option<Arc<FileIndex>> {
        let (current, file) = {
            let s = lock(&self.shared);
            (s.index.current.clone(), s.index.cache_path.clone())
        };
        match current {
            Some(index) => paths
                .iter()
                .any(|p| p.starts_with(index.root()))
                .then_some(index),
            None => {
                let file = file?;
                paths
                    .iter()
                    .find_map(|p| load_index(&file, p))
                    .map(Arc::new)
            }
        }
    }
}
