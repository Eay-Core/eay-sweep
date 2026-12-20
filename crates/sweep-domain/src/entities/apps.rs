use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One related cache/config/data leftover discovered for an installed application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppLeftover {
    pub path: PathBuf,
    pub kind: String,
    pub bytes: u64,
}

/// An installed desktop application along with matched leftover locations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub name: String,
    pub bundle_id: Option<String>,
    pub version: Option<String>,
    pub app_path: PathBuf,
    pub app_bytes: u64,
    pub leftovers: Vec<AppLeftover>,
}

impl InstalledApp {
    pub fn leftover_bytes(&self) -> u64 {
        self.leftovers.iter().map(|l| l.bytes).sum()
    }

    pub fn total_bytes(&self) -> u64 {
        self.app_bytes + self.leftover_bytes()
    }
}
