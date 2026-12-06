use crate::entities::action_plan::{ActionOperation, ActionPlan};
use crate::error::DomainError;
use std::path::Path;

pub struct SafetyGuard;

impl SafetyGuard {
    const FORBIDDEN_PREFIXES: &'static [&'static str] = &[
        "/System",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/var",
        "C:\\Windows",
        "C:\\Program Files",
    ];

    const SENSITIVE_SEGMENTS: &'static [&'static str] = &[
        ".ssh",
        ".gnupg",
        ".aws",
        ".kube",
        "Keychains",
    ];

    pub fn validate_path(path: &Path) -> Result<(), DomainError> {
        if path.parent().is_none() {
            return Err(DomainError::ProtectedPathViolation(path.to_path_buf()));
        }

        let path_str = path.to_string_lossy();

        for prefix in Self::FORBIDDEN_PREFIXES {
            if path_str.starts_with(prefix) {
                return Err(DomainError::ProtectedPathViolation(path.to_path_buf()));
            }
        }

        for component in path.components() {
            let seg = component.as_os_str().to_string_lossy();
            if Self::SENSITIVE_SEGMENTS.contains(&seg.as_ref()) {
                return Err(DomainError::ProtectedPathViolation(path.to_path_buf()));
            }
        }

        Ok(())
    }

    pub fn validate_plan(plan: &ActionPlan) -> Result<(), DomainError> {
        for step in &plan.steps {
            Self::validate_path(&step.source_path)?;

            match step.operation {
                ActionOperation::Move | ActionOperation::Rename | ActionOperation::ArchiveZip => {
                    let dest = step.destination_path.as_ref().ok_or_else(|| {
                        DomainError::InvalidActionStep(format!(
                            "Step {} requires destination_path",
                            step.step_id
                        ))
                    })?;
                    Self::validate_path(dest)?;
                }
                ActionOperation::Trash => {}
            }
        }
        Ok(())
    }
}
