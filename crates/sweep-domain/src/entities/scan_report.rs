use crate::services::junk::JunkKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A path with its aggregated size in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizedPath {
    pub path: PathBuf,
    pub bytes: u64,
}

/// A regenerable cache / build-artifact directory found during a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JunkCandidate {
    pub path: PathBuf,
    pub kind: JunkKind,
    pub bytes: u64,
}

/// Storage breakdown of one scanned directory tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanReport {
    pub root: PathBuf,
    pub total_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    /// Immediate children of `root` (files and folders), largest first.
    pub children: Vec<SizedPath>,
    /// Largest individual files, largest first.
    pub largest_files: Vec<SizedPath>,
    /// Outermost junk directories (nested junk is folded into its parent), largest first.
    pub junk: Vec<JunkCandidate>,
}
