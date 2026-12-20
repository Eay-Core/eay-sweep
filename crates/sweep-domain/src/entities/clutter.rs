use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Types of harmless clutter detected during a clutter sweep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClutterKind {
    Screenshot,
    EmptyFolder,
    ZeroByteFile,
    BrokenSymlink,
}

impl ClutterKind {
    pub const ALL: [Self; 4] = [
        Self::Screenshot,
        Self::EmptyFolder,
        Self::ZeroByteFile,
        Self::BrokenSymlink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Screenshot => "Screenshot",
            Self::EmptyFolder => "Empty folder",
            Self::ZeroByteFile => "Zero-byte file",
            Self::BrokenSymlink => "Broken symlink",
        }
    }
}

/// One detected clutter item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClutterItem {
    pub kind: ClutterKind,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub detail: String,
}
