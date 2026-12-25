use crate::ports::{AppError, FileOperationPort};
use std::path::PathBuf;
use std::sync::Arc;
use sweep_domain::entities::action_plan::{ActionOperation, ActionPlan, ActionStep, RiskLevel};
use sweep_domain::entities::history::{HistoryItemKind, TrashedItem};
use sweep_domain::entities::scan_report::JunkCandidate;
use sweep_domain::services::safety_guard::SafetyGuard;
use uuid::Uuid;

/// Result of a clean: what went to the Trash (and where) and what failed (per item).
#[derive(Debug, Default)]
pub struct CleanOutcome {
    pub trashed: Vec<TrashedItem>,
    pub failed: Vec<(PathBuf, String)>,
    pub reclaimed_bytes: u64,
}

/// Something to move to the Trash: a junk folder or a duplicate file.
#[derive(Debug, Clone)]
pub struct TrashItem {
    pub path: PathBuf,
    pub bytes: u64,
    pub reason: String,
}

impl From<&JunkCandidate> for TrashItem {
    fn from(c: &JunkCandidate) -> Self {
        Self {
            path: c.path.clone(),
            bytes: c.bytes,
            reason: format!("Regenerable {}", c.kind.label()),
        }
    }
}

/// Moves selected items to the OS Trash through a validated [`ActionPlan`].
pub struct CleanJunkUseCase {
    executor: Arc<dyn FileOperationPort>,
}

impl CleanJunkUseCase {
    pub fn new(executor: Arc<dyn FileOperationPort>) -> Self {
        Self { executor }
    }

    /// Validates the whole plan with [`SafetyGuard`] before touching anything; a single
    /// protected path rejects the plan. Individual step failures are reported, not fatal.
    pub async fn execute(&self, candidates: &[TrashItem]) -> Result<CleanOutcome, AppError> {
        let plan = plan_trash(candidates);
        SafetyGuard::validate_plan(&plan)?;

        let mut outcome = CleanOutcome::default();
        for (step, candidate) in plan.steps.iter().zip(candidates) {
            match self.executor.execute_step(step).await {
                Ok(in_trash) => {
                    outcome.trashed.push(TrashedItem {
                        original: step.source_path.clone(),
                        in_trash,
                        bytes: candidate.bytes,
                        restored: false,
                        kind: HistoryItemKind::Trash,
                    });
                    outcome.reclaimed_bytes += candidate.bytes;
                }
                Err(e) => outcome
                    .failed
                    .push((step.source_path.clone(), e.to_string())),
            }
        }
        Ok(outcome)
    }

    /// Like [`Self::execute`] for an app and its `leftovers`, which stay when the app does.
    pub async fn uninstall(
        &self,
        app: &TrashItem,
        leftovers: &[TrashItem],
    ) -> Result<CleanOutcome, AppError> {
        SafetyGuard::validate_plan(&plan_trash(leftovers))?;
        let mut outcome = self.execute(std::slice::from_ref(app)).await?;
        if !outcome.failed.is_empty() {
            return Ok(outcome);
        }
        let rest = self.execute(leftovers).await?;
        outcome.trashed.extend(rest.trashed);
        outcome.failed.extend(rest.failed);
        outcome.reclaimed_bytes += rest.reclaimed_bytes;
        Ok(outcome)
    }
}

/// Builds a Trash-only [`ActionPlan`] for the given items.
pub fn plan_trash(candidates: &[TrashItem]) -> ActionPlan {
    ActionPlan {
        plan_id: Uuid::new_v4(),
        summary: format!("Move {} item(s) to Trash", candidates.len()),
        estimated_reclaimed_bytes: candidates.iter().map(|c| c.bytes).sum(),
        steps: candidates
            .iter()
            .map(|c| ActionStep {
                step_id: Uuid::new_v4(),
                operation: ActionOperation::Trash,
                source_path: c.path.clone(),
                destination_path: None,
                risk_level: RiskLevel::Safe,
                reason: c.reason.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::Mutex;
    use sweep_domain::services::junk::JunkKind;

    #[derive(Default)]
    struct FakeExecutor {
        executed: Mutex<Vec<PathBuf>>,
    }

    #[async_trait]
    impl FileOperationPort for FakeExecutor {
        async fn execute_step(&self, step: &ActionStep) -> Result<Option<PathBuf>, AppError> {
            if step.source_path.ends_with("locked") {
                return Err(AppError::Io("permission denied".into()));
            }
            self.executed.lock().unwrap().push(step.source_path.clone());
            Ok(Some(
                PathBuf::from("/Trash").join(step.source_path.file_name().unwrap()),
            ))
        }

        async fn restore(&self, _: &std::path::Path, _: &std::path::Path) -> Result<(), AppError> {
            unimplemented!()
        }
    }

    fn junk(p: &str, bytes: u64) -> TrashItem {
        TrashItem::from(&JunkCandidate {
            path: PathBuf::from(p),
            kind: JunkKind::NodeModules,
            bytes,
        })
    }

    #[tokio::test]
    async fn trashes_items_and_reports_per_item_failures() {
        let exec = Arc::new(FakeExecutor::default());
        let uc = CleanJunkUseCase::new(exec.clone());
        let out = uc
            .execute(&[
                junk("/Users/a/web/node_modules", 40),
                junk("/Users/a/locked", 9),
            ])
            .await
            .unwrap();
        assert_eq!(out.trashed.len(), 1);
        assert_eq!(
            out.trashed[0].original,
            PathBuf::from("/Users/a/web/node_modules")
        );
        assert_eq!(
            out.trashed[0].in_trash,
            Some(PathBuf::from("/Trash/node_modules"))
        );
        assert_eq!(out.reclaimed_bytes, 40);
        assert_eq!(out.failed.len(), 1);
    }

    #[tokio::test]
    async fn an_app_that_stays_keeps_its_data() {
        let exec = Arc::new(FakeExecutor::default());
        let uc = CleanJunkUseCase::new(exec.clone());
        let data = [junk("/Users/a/data", 5)];
        let stays = uc.uninstall(&junk("/Apps/locked", 9), &data).await.unwrap();
        assert_eq!(stays.failed.len(), 1);
        assert!(exec.executed.lock().unwrap().is_empty());
        let out = uc.uninstall(&junk("/Apps/x", 9), &data).await.unwrap();
        assert_eq!((out.trashed.len(), out.reclaimed_bytes), (2, 14));
    }

    #[tokio::test]
    async fn protected_path_rejects_whole_plan_before_any_mutation() {
        let exec = Arc::new(FakeExecutor::default());
        let uc = CleanJunkUseCase::new(exec.clone());
        let res = uc
            .execute(&[
                junk("/Users/a/web/node_modules", 1),
                junk("/Users/a/.ssh/node_modules", 1),
            ])
            .await;
        assert!(matches!(res, Err(AppError::Domain(_))));
        assert!(exec.executed.lock().unwrap().is_empty());
    }
}
