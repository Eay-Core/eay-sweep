use crate::services::file_kind::{FileCategory, Language};
use crate::services::junk::JunkKind;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A path with its aggregated size in bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizedPath {
    pub path: PathBuf,
    pub bytes: u64,
    /// Reports saved by older versions lack it.
    #[serde(default)]
    pub is_file: bool,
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
    /// Bytes and file counts per file type, largest first (empty types omitted).
    pub categories: Vec<CategoryStat>,
    /// Source files per language outside dependency/build folders, most files first.
    pub languages: Vec<LanguageStat>,
    /// Folders that could not be read (e.g. privacy-protected without Full Disk Access).
    /// At most a sample is kept; `unreadable_count` is the full number.
    pub unreadable: Vec<PathBuf>,
    pub unreadable_count: u64,
}

/// Size of one file type within a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryStat {
    pub category: FileCategory,
    pub bytes: u64,
    pub files: u64,
}

/// Source files of one language within a scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanguageStat {
    pub language: Language,
    pub bytes: u64,
    pub files: u64,
}
