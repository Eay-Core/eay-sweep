use crate::use_cases::analyze_disk::DirSummary;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use sweep_domain::entities::action_plan::{ActionPlan, ActionStep};
use sweep_domain::entities::history::CleanupRecord;
use sweep_domain::error::DomainError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Domain(#[from] DomainError),

    #[error("Filesystem operation failed: {0}")]
    Io(String),

    #[error("AI Agent communication failed: {0}")]
    Agent(String),

    #[error("Persistence error: {0}")]
    Storage(String),
}

#[derive(Debug, Clone)]
pub struct ScannedFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified_unix: i64,
    pub is_dir: bool,
}

#[async_trait]
pub trait FileScannerPort: Send + Sync {
    async fn scan_directory(&self, root: &Path) -> Result<Vec<ScannedFile>, AppError>;

    /// Blocking: walks `root` and folds it bottom-up into one [`DirSummary`], built with
    /// [`DirSummary::root`] / [`DirSummary::add_file`] / [`DirSummary::add_dir`] /
    /// [`DirSummary::merge`]. Never holds the full file list. Run it off the async executor.
    fn summarize_directory(&self, root: &Path, top_files: usize) -> Result<DirSummary, AppError>;

    /// Blocking: regular files of at least `min_size` bytes under `root`, skipping symlinks,
    /// repeat hard links, `.git` and dependency/build folders. `size` is the logical length.
    fn list_files(&self, root: &Path, min_size: u64) -> Result<Vec<ScannedFile>, AppError>;
}

/// Blocking content hash; called from many threads at once.
pub trait ContentHasherPort: Send + Sync {
    /// Hash of the first `limit` bytes, or of the whole file when `limit` is `None`.
    fn hash(&self, path: &Path, limit: Option<u64>) -> Result<[u8; 32], AppError>;
}

#[async_trait]
pub trait FileOperationPort: Send + Sync {
    /// Runs one step. For a Trash step, returns where the item landed when the OS says so.
    async fn execute_step(&self, step: &ActionStep) -> Result<Option<PathBuf>, AppError>;

    /// Moves `in_trash` back to `original`. Never overwrites an existing `original`.
    async fn restore(&self, in_trash: &Path, original: &Path) -> Result<(), AppError>;

    /// Moves a relocated file/folder at `current_path` back to `original`.
    /// Never overwrites an existing `original`.
    async fn restore_moved(&self, _current_path: &Path, _original: &Path) -> Result<(), AppError> {
        Err(AppError::Io(
            "Move undo is not supported by this executor".into(),
        ))
    }
}

#[async_trait]
pub trait AiAgentPort: Send + Sync {
    async fn generate_action_plan(
        &self,
        prompt: &str,
        context_summary: &str,
    ) -> Result<ActionPlan, AppError>;
}

/// Blocking store of executed cleanups, oldest first.
pub trait HistoryRepoPort: Send + Sync {
    /// All records; an empty list when nothing was stored yet.
    fn load(&self) -> Result<Vec<CleanupRecord>, AppError>;
    /// Replaces the stored records.
    fn save(&self, records: &[CleanupRecord]) -> Result<(), AppError>;
}
