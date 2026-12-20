use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A single regenerable build/dependency folder inside a Git repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoArtifact {
    pub path: PathBuf,
    pub label: String,
    pub bytes: u64,
}

/// A discovered Git repository with staleness and reclaimable artifact sizes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRepoEntry {
    pub name: String,
    pub path: PathBuf,
    /// Last modification timestamp (Unix seconds) from `.git/logs/HEAD`, `.git/index`, or repo root.
    pub last_activity_unix: i64,
    /// Whole days since `last_activity_unix` at scan time.
    pub idle_days: u64,
    pub branch: Option<String>,
    pub artifacts: Vec<RepoArtifact>,
}

impl GitRepoEntry {
    pub fn reclaimable_bytes(&self) -> u64 {
        self.artifacts.iter().map(|a| a.bytes).sum()
    }
}

/// Age filter used by the Git-Aware Developer Cleaner UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepoAgeFilter {
    #[default]
    All,
    Days30,
    Days60,
    Days90,
}

impl RepoAgeFilter {
    pub const ALL: [RepoAgeFilter; 4] = [Self::All, Self::Days30, Self::Days60, Self::Days90];

    pub fn min_days(self) -> u64 {
        match self {
            Self::All => 0,
            Self::Days30 => 30,
            Self::Days60 => 60,
            Self::Days90 => 90,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All repos",
            Self::Days30 => "Idle 30d+",
            Self::Days60 => "Idle 60d+",
            Self::Days90 => "Idle 90d+",
        }
    }
}
