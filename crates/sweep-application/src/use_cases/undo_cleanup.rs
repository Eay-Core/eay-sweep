use crate::ports::FileOperationPort;
use std::path::PathBuf;
use std::sync::Arc;
use sweep_domain::entities::history::{CleanupRecord, HistoryItemKind};

/// Result of an undo: how many items came back and which could not (with why).
#[derive(Debug, Default)]
pub struct UndoOutcome {
    pub restored: usize,
    pub failed: Vec<(PathBuf, String)>,
}

/// Puts the items of a [`CleanupRecord`] back where they were, marking each restored one.
pub struct UndoCleanupUseCase {
    ops: Arc<dyn FileOperationPort>,
}

impl UndoCleanupUseCase {
    pub fn new(ops: Arc<dyn FileOperationPort>) -> Self {
        Self { ops }
    }

    /// Per-item: one failure (emptied Trash, path taken again) does not stop the rest.
    pub async fn undo(&self, record: &mut CleanupRecord) -> UndoOutcome {
        let mut out = UndoOutcome::default();
        for item in record.items.iter_mut().filter(|i| !i.restored) {
            let Some(location) = &item.in_trash else {
                let msg = match item.kind {
                    HistoryItemKind::Trash => "Trash location unknown",
                    HistoryItemKind::Move => "Destination location unknown",
                };
                out.failed.push((item.original.clone(), msg.into()));
                continue;
            };
            let res = match item.kind {
                HistoryItemKind::Trash => self.ops.restore(location, &item.original).await,
                HistoryItemKind::Move => self.ops.restore_moved(location, &item.original).await,
            };
            match res {
                Ok(()) => {
                    item.restored = true;
                    out.restored += 1;
                }
                Err(e) => out.failed.push((item.original.clone(), e.to_string())),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::AppError;
    use async_trait::async_trait;
    use std::path::Path;
    use sweep_domain::entities::action_plan::ActionStep;
    use sweep_domain::entities::history::TrashedItem;

    struct FakeOps;

    #[async_trait]
    impl FileOperationPort for FakeOps {
        async fn execute_step(&self, _: &ActionStep) -> Result<Option<PathBuf>, AppError> {
            unimplemented!()
        }
        async fn restore(&self, in_trash: &Path, _: &Path) -> Result<(), AppError> {
            if in_trash.ends_with("gone") {
                Err(AppError::Io("no longer in the Trash".into()))
            } else {
                Ok(())
            }
        }
        async fn restore_moved(&self, current: &Path, _: &Path) -> Result<(), AppError> {
            if current.ends_with("missing") {
                Err(AppError::Io("moved item missing".into()))
            } else {
                Ok(())
            }
        }
    }

    fn item(orig: &str, in_trash: Option<&str>, restored: bool) -> TrashedItem {
        TrashedItem {
            original: PathBuf::from(orig),
            in_trash: in_trash.map(PathBuf::from),
            bytes: 1,
            restored,
            kind: HistoryItemKind::Trash,
        }
    }

    #[tokio::test]
    async fn restores_what_it_can_and_skips_restored_items() {
        let mut rec = CleanupRecord::new(
            PathBuf::from("/u"),
            "file",
            vec![
                item("/u/a", Some("/T/a"), false),
                item("/u/b", Some("/T/gone"), false),
                item("/u/c", None, false),
                item("/u/d", Some("/T/gone"), true), // already back: not retried
            ],
        );
        let out = UndoCleanupUseCase::new(Arc::new(FakeOps))
            .undo(&mut rec)
            .await;
        assert_eq!(out.restored, 1);
        assert_eq!(out.failed.len(), 2);
        assert!(rec.items[0].restored && !rec.items[1].restored);
        assert_eq!(rec.restorable(), 1); // /u/b can be retried
    }

    #[tokio::test]
    async fn dispatches_move_items_to_restore_moved() {
        let mut rec = CleanupRecord::new(
            PathBuf::from("/u"),
            "step",
            vec![
                TrashedItem {
                    original: PathBuf::from("/u/report.pdf"),
                    in_trash: Some(PathBuf::from("/u/Documents/report.pdf")),
                    bytes: 120,
                    restored: false,
                    kind: HistoryItemKind::Move,
                },
                TrashedItem {
                    original: PathBuf::from("/u/old.pdf"),
                    in_trash: Some(PathBuf::from("/u/Documents/missing")),
                    bytes: 80,
                    restored: false,
                    kind: HistoryItemKind::Move,
                },
            ],
        );
        assert!(rec.has_moves());
        let out = UndoCleanupUseCase::new(Arc::new(FakeOps))
            .undo(&mut rec)
            .await;
        assert_eq!(out.restored, 1);
        assert_eq!(out.failed.len(), 1);
        assert!(rec.items[0].restored);
        assert!(!rec.items[1].restored);
    }
}
