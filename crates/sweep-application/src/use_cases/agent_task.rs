use crate::ports::{AiAgentPort, AppError, FileOperationPort, FileScannerPort, HistoryRepoPort};
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use sweep_domain::entities::action_plan::ActionPlan;
use sweep_domain::entities::history::{CleanupRecord, HistoryItemKind, TrashedItem};
use sweep_domain::services::safety_guard::SafetyGuard;

pub struct AgentTaskUseCase {
    scanner: Arc<dyn FileScannerPort>,
    agent: Arc<dyn AiAgentPort>,
    executor: Arc<dyn FileOperationPort>,
    history: Arc<dyn HistoryRepoPort>,
}

impl AgentTaskUseCase {
    pub fn new(
        scanner: Arc<dyn FileScannerPort>,
        agent: Arc<dyn AiAgentPort>,
        executor: Arc<dyn FileOperationPort>,
        history: Arc<dyn HistoryRepoPort>,
    ) -> Self {
        Self {
            scanner,
            agent,
            executor,
            history,
        }
    }

    /// Step 1: Generate and validate a dry-run ActionPlan (no disk mutations yet).
    pub async fn draft_plan(
        &self,
        target_dir: &Path,
        user_prompt: &str,
    ) -> Result<ActionPlan, AppError> {
        SafetyGuard::validate_path(target_dir)?;

        let files = self.scanner.scan_directory(target_dir).await?;
        let summary = format!(
            "Target directory: {} | Total entries: {}",
            target_dir.display(),
            files.len()
        );

        let plan = self
            .agent
            .generate_action_plan(user_prompt, &summary)
            .await?;

        SafetyGuard::validate_plan(&plan)?;

        Ok(plan)
    }

    /// Step 2: Execute a user-approved ActionPlan and persist audit log for rollback.
    pub async fn commit_plan(&self, plan: &ActionPlan) -> Result<(), AppError> {
        SafetyGuard::validate_plan(plan)?;

        let mut items = Vec::new();
        for step in &plan.steps {
            let in_trash = self.executor.execute_step(step).await?;
            items.push(TrashedItem {
                original: step.source_path.clone(),
                in_trash,
                bytes: 0,
                restored: false,
                kind: HistoryItemKind::Trash,
            });
        }

        let mut records = self.history.load()?;
        records.push(CleanupRecord::new(target_root(plan), "item", items));
        self.history.save(&records)
    }
}

/// Parent folder of the plan's first step (empty when the plan has no steps).
fn target_root(plan: &ActionPlan) -> PathBuf {
    plan.steps
        .first()
        .and_then(|s| s.source_path.parent())
        .map(PathBuf::from)
        .unwrap_or_default()
}
