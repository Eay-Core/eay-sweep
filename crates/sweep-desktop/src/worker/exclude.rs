//! The exclusion list: folders that are never scanned or cleaned.

use super::{Job, Worker, lock};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sweep_domain::value_objects::exclusions::Exclusions;
use sweep_infrastructure::exclusions::{load_exclusions, save_exclusions};

#[derive(Default)]
pub(super) struct ExclusionsFile {
    path: Option<PathBuf>,
    /// The file could not be read. It is kept aside before the first save replaces it.
    damaged: bool,
}

impl Worker {
    pub fn init_exclusions(&self, path: Option<PathBuf>) {
        let loaded = path
            .as_deref()
            .map_or_else(|| Ok(<_>::default()), load_exclusions);
        let error = {
            let mut s = lock(&self.shared);
            s.exclusions_file = ExclusionsFile {
                path,
                damaged: loaded.is_err(),
            };
            match loaded {
                Ok(list) => {
                    s.exclusions = Arc::new(list);
                    None
                }
                Err(e) => Some(e),
            }
        };
        if let Some(e) = error {
            self.notify(
                "Excluded folders not loaded",
                format!("No folder is protected until you add them again in Preferences. {e}"),
                false,
            );
        }
    }

    pub fn exclusions(&self) -> Arc<Exclusions> {
        lock(&self.shared).exclusions.clone()
    }

    /// Replaces the list, saves it, and drops every result made with the old one. `current`
    /// (the open folder) is scanned again.
    pub fn set_exclusions(&self, list: Exclusions, current: &Path) {
        let store = {
            let mut s = lock(&self.shared);
            s.exclusions = Arc::new(list.clone());
            // Running scans see the new list when they stop, and start over.
            for job in s.jobs.values() {
                if let Job::Scanning { scanner, .. } = job {
                    scanner.cancel.store(true, Ordering::Relaxed);
                }
            }
            s.dup_jobs.values().for_each(super::dupes::DupJob::cancel);
            s.files_jobs
                .values()
                .for_each(super::files::FilesJob::cancel);
            for job in s.index.jobs.values() {
                job.cancel.store(true, Ordering::Relaxed);
            }
            s.results.clear();
            s.growth.clear();
            s.dup_results.clear();
            s.files_results.clear();
            s.extras.clear_listings();
            s.scan_store.clone()
        };
        if let Err(e) = self.save_list(&list) {
            self.notify(
                "Excluded folders not saved",
                format!("The list applies until you close the app. {e}"),
                false,
            );
        }
        if let Some(store) = store {
            store.clear();
        }
        self.drop_index();
        self.scan(current.to_path_buf());
    }

    fn save_list(&self, list: &Exclusions) -> Result<(), String> {
        let (path, damaged) = {
            let mut s = lock(&self.shared);
            let file = &mut s.exclusions_file;
            (file.path.clone(), std::mem::take(&mut file.damaged))
        };
        let Some(path) = path else { return Ok(()) };
        if damaged {
            let aside = path.with_extension("damaged.json");
            std::fs::rename(&path, &aside).map_err(|e| e.to_string())?;
        }
        save_exclusions(&path, list)
    }
}
