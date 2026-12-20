use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Categories of deep developer and AI model caches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeepCategory {
    AiModels,
    XcodeSimulators,
    Docker,
    PackageCaches,
}

impl DeepCategory {
    pub const ALL: [Self; 4] = [
        Self::AiModels,
        Self::XcodeSimulators,
        Self::Docker,
        Self::PackageCaches,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AiModels => "AI Models",
            Self::XcodeSimulators => "Xcode & Simulators",
            Self::Docker => "Docker",
            Self::PackageCaches => "Package Caches",
        }
    }
}

/// One reclaimable deep dev or AI model cache entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeepCleanItem {
    pub id: String,
    pub category: DeepCategory,
    pub label: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub detail: String,
}

/// One row from `docker system df`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockerDiskRow {
    pub kind: String,
    pub size: String,
    pub reclaimable: String,
}

/// Result of scanning deep dev & AI model caches plus Docker disk usage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeepDevReport {
    pub items: Vec<DeepCleanItem>,
    pub docker_available: bool,
    pub docker_rows: Vec<DockerDiskRow>,
}

impl DeepDevReport {
    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.size_bytes).sum()
    }
}
