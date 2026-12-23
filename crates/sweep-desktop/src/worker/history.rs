//! Cleanup history and Undo: records each clean, restores a record's items in the background.

use super::{Job, Notice, Worker, lock, run};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;
use sweep_application::ports::HistoryRepoPort;
use sweep_application::use_cases::undo_cleanup::UndoCleanupUseCase;
use sweep_domain::entities::history::CleanupRecord;
use uuid::Uuid;

impl Worker {
    /// A worker that loads and persists cleanup history through `repo`.
    pub fn with_history(repo: Arc<dyn HistoryRepoPort>) -> Self {
        let w = Self {
            history: Some(repo.clone()),
            ..Self::default()
        };
        match repo.load() {
            Ok(records) => lock(&w.shared).records = records,
            Err(e) => eprintln!("eay-sweep: history not loaded: {e}"),
        }
        w
    }

    /// Executed cleanups, oldest first.
    pub fn history(&self) -> Vec<CleanupRecord> {
        lock(&self.shared).records.clone()
    }

    /// Writes the in-memory history out (outside the lock: it is file IO).
    pub(super) fn save_history(&self) {
        let Some(repo) = &self.history else { return };
        let records = self.history();
        if let Err(e) = repo.save(&records) {
            eprintln!("eay-sweep: history not saved: {e}");
        }
    }

    /// Restores the items of record `id` from the Trash, then rescans its folder.
    pub fn undo(&self, id: Uuid) {
        let record = {
            let mut s = lock(&self.shared);
            let Some(record) = s.records.iter().find(|r| r.id == id).cloned() else {
                return;
            };
            if s.jobs.contains_key(&record.root) {
                return;
            }
            // Sizes change for the folder, everything above it and everything inside it.
            let root = record.root.clone();
            s.results
                .retain(|k, _| !(k.starts_with(&root) || root.starts_with(k)));
            s.dup_results
                .retain(|k, _| !(k.starts_with(&root) || root.starts_with(k)));
            s.jobs.insert(
                root,
                Job::Cleaning {
                    started: Instant::now(),
                },
            );
            record
        };
        self.spawn(move |worker| {
            let mut record = record;
            let executor = Arc::new(worker.trash_executor());
            let out = run(UndoCleanupUseCase::new(executor).undo(&mut record));
            let restored: HashSet<_> = record
                .items
                .iter()
                .filter(|i| i.restored)
                .map(|i| i.original.clone())
                .collect();
            if !restored.is_empty() {
                // The index has no sizes for what came back: build it again when needed.
                worker.forget_index(&restored);
                worker.mark_saved_outdated(&restored);
            }
            let mut s = lock(&worker.shared);
            s.jobs.remove(&record.root);
            s.notices.push(match out {
                Ok(out) => {
                    let mut text = format!(
                        "Restored {} to the original location.",
                        plural(out.restored, "item")
                    );
                    if let Some((path, err)) = out.failed.first() {
                        text += &format!(
                            " {} could not be restored (e.g. {}: {err}).",
                            out.failed.len(),
                            path.display()
                        );
                    }
                    Notice {
                        title: if out.failed.is_empty() {
                            "Undone"
                        } else {
                            "Partly undone"
                        },
                        text,
                        ok: out.failed.is_empty(),
                    }
                }
                Err(e) => Notice {
                    title: "Undo failed",
                    text: e,
                    ok: false,
                },
            });
            let root = record.root.clone();
            if let Some(slot) = s.records.iter_mut().find(|r| r.id == record.id) {
                *slot = record;
            }
            drop(s);
            worker.save_history();
            worker.scan(root);
        });
    }
}

fn plural(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use sweep_application::ports::AppError;

    #[derive(Default)]
    struct MemRepo(Mutex<Vec<CleanupRecord>>);

    impl HistoryRepoPort for MemRepo {
        fn load(&self) -> Result<Vec<CleanupRecord>, AppError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, records: &[CleanupRecord]) -> Result<(), AppError> {
            *self.0.lock().unwrap() = records.to_vec();
            Ok(())
        }
    }

    #[test]
    fn loads_history_and_persists_undo_results() {
        let repo = Arc::new(MemRepo::default());
        // Item with no Trash location: undo reports it as failed, nothing is touched on disk.
        let rec = CleanupRecord::new(
            PathBuf::from("/nonexistent-sweep-root"),
            "file",
            vec![sweep_domain::entities::history::TrashedItem {
                original: PathBuf::from("/nonexistent-sweep-root/a"),
                in_trash: None,
                bytes: 5,
                restored: false,
                kind: sweep_domain::entities::history::HistoryItemKind::Trash,
            }],
        );
        repo.save(std::slice::from_ref(&rec)).unwrap();
        let w = Worker::with_history(repo.clone());
        assert_eq!(w.history(), std::slice::from_ref(&rec));

        w.undo(rec.id);
        let mut notices = Vec::new();
        for _ in 0..500 {
            notices = w.take_notices();
            if !notices.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let n = notices.first().expect("undo finished");
        assert!(!n.ok && n.title == "Partly undone");
        assert_eq!(repo.load().unwrap().len(), 1);
    }
}
