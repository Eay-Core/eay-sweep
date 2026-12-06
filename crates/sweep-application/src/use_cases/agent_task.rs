use crate::ports::{AiAgentPort, AppError, FileOperationPort, FileScannerPort, HistoryRepoPort};
use std::path::Path;
use std::sync::Arc;
use sweep_domain::entities::action_plan::ActionPlan;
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

        for step in &plan.steps {
            self.executor.execute_step(step).await?;
        }

        self.history.record_executed_plan(plan).await?;
        Ok(())
    }
}
