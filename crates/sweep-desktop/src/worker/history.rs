//! Cleanup history and Undo: records each clean, restores a record's items in the background.

use super::{Job, Notice, Worker, lock, run};
use std::sync::Arc;
use std::time::Instant;
use sweep_application::ports::HistoryRepoPort;
use sweep_application::use_cases::undo_cleanup::UndoCleanupUseCase;
use sweep_domain::entities::history::CleanupRecord;
use sweep_infrastructure::trash_executor::TrashExecutor;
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
        let worker = self.clone();
        std::thread::spawn(move || {
            let mut record = record;
            let out = run(UndoCleanupUseCase::new(Arc::new(TrashExecutor)).undo(&mut record));
            let mut s = lock(&worker.shared);
            s.jobs.remove(&record.root);
            let id = s.notice.as_ref().map_or(1, |n| n.id + 1);
            s.notice = Some(match out {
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
                        id,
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
                    id,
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
        for _ in 0..500 {
            if w.notice().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let n = w.notice().expect("undo finished");
        assert!(!n.ok && n.title == "Partly undone");
        assert_eq!(repo.load().unwrap().len(), 1);
    }
}
