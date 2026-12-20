use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Action executed when an automation rule matches a file or folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    Trash,
    ArchiveCategory,
}

/// A saved, reusable housekeeping rule evaluated safely against a target folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutomationRule {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub folder: PathBuf,
    /// Lowercase file extensions without leading dot (empty matches all files).
    pub extensions: Vec<String>,
    /// Minimum age (days since last modification).
    pub older_than_days: u64,
    /// Minimum file size in megabytes (0 matches all sizes).
    pub min_size_mb: u64,
    pub action: RuleAction,
}

impl AutomationRule {
    /// Sensible built-in starter rules created on first run.
    pub fn defaults(home: Option<&std::path::Path>) -> Vec<Self> {
        let downloads = home
            .map(|h| h.join("Downloads"))
            .unwrap_or_else(|| PathBuf::from("."));
        vec![
            Self {
                id: Uuid::new_v4(),
                name: "Old installers in Downloads (>30d)".into(),
                enabled: true,
                folder: downloads.clone(),
                extensions: vec!["dmg", "pkg", "exe", "msi", "appimage", "deb"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                older_than_days: 30,
                min_size_mb: 0,
                action: RuleAction::Trash,
            },
            Self {
                id: Uuid::new_v4(),
                name: "Large stale archives (>90d, >100 MB)".into(),
                enabled: false,
                folder: downloads.clone(),
                extensions: vec!["zip", "tar", "gz", "7z", "rar", "xz"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                older_than_days: 90,
                min_size_mb: 100,
                action: RuleAction::Trash,
            },
            Self {
                id: Uuid::new_v4(),
                name: "Sort Downloads documents by category".into(),
                enabled: false,
                folder: downloads,
                extensions: vec!["pdf", "doc", "docx", "xls", "xlsx", "csv", "ppt", "pptx"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                older_than_days: 7,
                min_size_mb: 0,
                action: RuleAction::ArchiveCategory,
            },
        ]
    }
}
