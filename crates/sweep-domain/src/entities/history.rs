use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// How a recorded cleanup entry was changed on disk.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryItemKind {
    #[default]
    Trash,
    Move,
}

/// One item a cleanup moved to the Trash or relocated via an ActionPlan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashedItem {
    pub original: PathBuf,
    /// Where the item landed (Trash path for `Trash`, destination path for `Move`). Needed for Undo.
    pub in_trash: Option<PathBuf>,
    pub bytes: u64,
    #[serde(default)]
    pub restored: bool,
    #[serde(default)]
    pub kind: HistoryItemKind,
}

/// One executed cleanup, newest last in the history file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupRecord {
    pub id: Uuid,
    pub at_unix: i64,
    /// Folder the cleanup ran in.
    pub root: PathBuf,
    /// What was trashed or moved, e.g. "folder", "file", or "step".
    pub noun: String,
    pub items: Vec<TrashedItem>,
}

impl CleanupRecord {
    pub fn new(root: PathBuf, noun: &str, items: Vec<TrashedItem>) -> Self {
        Self {
            id: Uuid::new_v4(),
            at_unix: chrono::Utc::now().timestamp(),
            root,
            noun: noun.to_string(),
            items,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    /// Items Undo can still try: not restored yet and with a known location.
    pub fn restorable(&self) -> usize {
        self.items
            .iter()
            .filter(|i| !i.restored && i.in_trash.is_some())
            .count()
    }

    pub fn fully_restored(&self) -> bool {
        self.items.iter().all(|i| i.restored)
    }

    /// True if any item in this record is a move/rename rather than a trash.
    pub fn has_moves(&self) -> bool {
        self.items.iter().any(|i| i.kind == HistoryItemKind::Move)
    }
}
