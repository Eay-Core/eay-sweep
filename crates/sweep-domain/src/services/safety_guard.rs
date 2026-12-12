use crate::entities::action_plan::{ActionOperation, ActionPlan};
use crate::error::DomainError;
use std::path::Path;

pub struct SafetyGuard;

impl SafetyGuard {
    /// Lowercase, `/`-separated. Windows entries match on any drive letter.
    const FORBIDDEN_PREFIXES: &'static [&'static str] = &[
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/etc",
        "/var",
        "/windows",
        "/program files",
        "/programdata",
    ];

    const SENSITIVE_SEGMENTS: &'static [&'static str] =
        &[".ssh", ".gnupg", ".aws", ".kube", "Keychains"];

    pub fn validate_path(path: &Path) -> Result<(), DomainError> {
        if path.parent().is_none() {
            return Err(DomainError::ProtectedPathViolation(path.to_path_buf()));
        }

        // macOS and Windows file systems are case-insensitive, and Windows accepts both
        // separators plus the `\\?\` prefix that `canonicalize` adds.
        let norm = path.to_string_lossy().replace('\\', "/").to_lowercase();
        let norm = norm.strip_prefix("//?/").unwrap_or(&norm);
        let norm = match norm.as_bytes() {
            [_, b':', ..] => &norm[2..],
            _ => norm,
        };
        if Self::FORBIDDEN_PREFIXES.iter().any(|p| norm.starts_with(p)) {
            return Err(DomainError::ProtectedPathViolation(path.to_path_buf()));
        }

        for seg in norm.split('/') {
            if Self::SENSITIVE_SEGMENTS
                .iter()
                .any(|s| s.eq_ignore_ascii_case(seg))
            {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_system_paths_on_every_platform_spelling() {
        for p in [
            "/System/Library",
            "/system/library",
            "/usr/local/bin",
            "C:\\Windows\\System32",
            "c:\\windows",
            "D:\\Program Files (x86)\\App",
            "C:/ProgramData/x",
            "\\\\?\\C:\\Windows\\x",
            "/Users/a/.SSH/id",
            "C:\\Users\\a\\.ssh\\id",
        ] {
            assert!(SafetyGuard::validate_path(Path::new(p)).is_err(), "{p}");
        }
        for p in [
            "/Users/a/web/node_modules",
            "C:\\Users\\a\\web\\node_modules",
        ] {
            assert!(SafetyGuard::validate_path(Path::new(p)).is_ok(), "{p}");
        }
    }
}
