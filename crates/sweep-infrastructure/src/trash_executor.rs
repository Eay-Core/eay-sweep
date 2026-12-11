use async_trait::async_trait;
use sweep_application::ports::{AppError, FileOperationPort};
use sweep_domain::entities::action_plan::{ActionOperation, ActionStep};
use sweep_domain::services::safety_guard::SafetyGuard;

/// Executes plan steps against the real filesystem. Only `Trash` is supported in Phase 1,
/// so every mutation stays recoverable from the OS Trash.
pub struct TrashExecutor;

#[async_trait]
impl FileOperationPort for TrashExecutor {
    async fn execute_step(&self, step: &ActionStep) -> Result<(), AppError> {
        if step.operation != ActionOperation::Trash {
            return Err(AppError::Io(format!(
                "{:?} is not supported yet",
                step.operation
            )));
        }
        let path = step.source_path.clone();
        // Re-check at the trust boundary: callers may bypass the use case.
        if !path.is_absolute() {
            return Err(AppError::Io(format!(
                "{} is not an absolute path",
                path.display()
            )));
        }
        SafetyGuard::validate_path(&path)?;
        tokio::task::spawn_blocking(move || trash::delete(&path))
            .await
            .map_err(|e| AppError::Io(e.to_string()))?
            .map_err(|e| AppError::Io(e.to_string()))
    }
}

/// Permanently empties the user's Trash by asking Finder, which works without Full Disk
/// Access (macOS asks once for permission to control Finder). macOS only.
pub fn empty_trash() -> Result<(), AppError> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args(["-e", "tell application \"Finder\" to empty trash"])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(AppError::Io(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }
    #[cfg(not(target_os = "macos"))]
    Err(AppError::Io(
        "emptying the Trash is only supported on macOS".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use sweep_domain::entities::action_plan::RiskLevel;
    use uuid::Uuid;

    fn step(op: ActionOperation, p: &str) -> ActionStep {
        ActionStep {
            step_id: Uuid::new_v4(),
            operation: op,
            source_path: PathBuf::from(p),
            destination_path: None,
            risk_level: RiskLevel::Safe,
            reason: String::new(),
        }
    }

    #[tokio::test]
    async fn rejects_unsupported_relative_and_protected_paths() {
        let ex = TrashExecutor;
        assert!(
            ex.execute_step(&step(ActionOperation::Move, "/Users/a/x"))
                .await
                .is_err()
        );
        assert!(
            ex.execute_step(&step(ActionOperation::Trash, "x/node_modules"))
                .await
                .is_err()
        );
        assert!(matches!(
            ex.execute_step(&step(ActionOperation::Trash, "/Users/a/.ssh/id"))
                .await,
            Err(AppError::Domain(_))
        ));
    }
}
