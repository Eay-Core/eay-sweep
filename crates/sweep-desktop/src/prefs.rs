//! Persisted user preferences (`preferences.json` alongside `history.json` and `rules.json`).

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const TOAST_DURATION_CHOICES: [u64; 4] = [4, 6, 10, 0];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Show a toast notification when a folder scan completes.
    pub notify_on_scan: bool,
    /// Show a toast notification when a cleanup/move-to-trash finishes.
    pub notify_on_clean: bool,
    /// Seconds before a toast automatically closes (`0` = stay until dismissed).
    pub toast_secs: u64,
    /// Quietly check GitHub Releases for a newer version on app startup.
    pub auto_check_updates: bool,
    /// Dry-run the cleanup rules every few minutes and toast when new files match.
    pub rule_auto_check: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            notify_on_scan: true,
            notify_on_clean: true,
            toast_secs: 6,
            auto_check_updates: true,
            rule_auto_check: false,
        }
    }
}

impl Preferences {
    pub fn load(path: Option<&Path>) -> Self {
        let Some(p) = path else {
            return Self::default();
        };
        std::fs::read(p)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: Option<&Path>) {
        let Some(p) = path else {
            return;
        };
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = sweep_infrastructure::fs_util::write_atomic(p, &json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_round_trip() {
        let prefs = Preferences::default();
        assert!(prefs.notify_on_scan);
        assert!(prefs.notify_on_clean);
        assert_eq!(prefs.toast_secs, 6);
        assert!(prefs.auto_check_updates);

        let json = serde_json::to_string(&prefs).unwrap();
        let back: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(back, prefs);
    }
}
