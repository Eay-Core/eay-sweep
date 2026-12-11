use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// One item a cleanup moved to the Trash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashedItem {
    pub original: PathBuf,
    /// Where the item landed in the Trash, when the OS reported it. Needed for Undo.
    pub in_trash: Option<PathBuf>,
    pub bytes: u64,
    #[serde(default)]
    pub restored: bool,
}

/// One executed cleanup, newest last in the history file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupRecord {
    pub id: Uuid,
    pub at_unix: i64,
    /// Folder the cleanup ran in.
    pub root: PathBuf,
    /// What was trashed, e.g. "folder" or "file".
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

    /// Items Undo can still try: not restored yet and with a known Trash location.
    pub fn restorable(&self) -> usize {
        self.items
            .iter()
            .filter(|i| !i.restored && i.in_trash.is_some())
            .count()
    }

    pub fn fully_restored(&self) -> bool {
        self.items.iter().all(|i| i.restored)
    }
}
