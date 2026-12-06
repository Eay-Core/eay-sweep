use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Protected system or sensitive path blocked by SafetyGuard: {0}")]
    ProtectedPathViolation(PathBuf),

    #[error("Invalid action step: {0}")]
    InvalidActionStep(String),

    #[error("Path does not exist or is inaccessible: {0}")]
    InvalidPath(PathBuf),
}
