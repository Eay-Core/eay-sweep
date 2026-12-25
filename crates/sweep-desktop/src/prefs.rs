//! Persisted user preferences (`preferences.json` alongside `history.json` and `rules.json`).

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const TOAST_DURATION_CHOICES: [u64; 4] = [4, 6, 10, 0];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    /// Follows the light or dark setting of the OS.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// What is painted behind the pages. Each has a dark and a light version.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    /// One colour, no gradient.
    Plain,
    #[default]
    Graphite,
    Amber,
    Ocean,
    Aurora,
    Forest,
    Dusk,
    Rose,
}

impl Background {
    pub const ALL: [Self; 8] = [
        Self::Plain,
        Self::Graphite,
        Self::Amber,
        Self::Ocean,
        Self::Aurora,
        Self::Forest,
        Self::Dusk,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Graphite => "Graphite",
            Self::Amber => "Amber",
            Self::Ocean => "Ocean",
            Self::Aurora => "Aurora",
            Self::Forest => "Forest",
            Self::Dusk => "Dusk",
            Self::Rose => "Rose",
        }
    }
}

/// How macOS blurs the desktop behind the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassBlur {
    /// Keeps the colours of the desktop strong.
    #[default]
    Vivid,
    Soft,
    /// Mostly grey, with a hint of colour.
    Frosted,
}

impl GlassBlur {
    pub const ALL: [Self; 3] = [Self::Vivid, Self::Soft, Self::Frosted];

    pub fn label(self) -> &'static str {
        match self {
            Self::Vivid => "Vivid",
            Self::Soft => "Soft",
            Self::Frosted => "Frosted",
        }
    }
}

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
    pub theme: ThemeChoice,
    pub background: Background,
    /// See-through cards, liquid glass for the sidebar and the top bar, and on macOS a window that
    /// shows the desktop.
    pub glass: bool,
    /// How much of the desktop shows, from 0 to 100: the most that text can bear.
    pub glass_transparency: u8,
    pub glass_blur: GlassBlur,
    /// How bright the edges of the glass are, from 0 to 100.
    pub glass_shine: u8,
    /// The Overview no longer asks for Full Disk Access.
    pub hide_access_banner: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            notify_on_scan: true,
            notify_on_clean: true,
            toast_secs: 6,
            auto_check_updates: true,
            rule_auto_check: false,
            theme: ThemeChoice::System,
            background: Background::default(),
            glass: true,
            glass_transparency: 75,
            glass_blur: GlassBlur::default(),
            glass_shine: 50,
            hide_access_banner: false,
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

    #[test]
    fn theme_follows_the_system_until_chosen() {
        let old: Preferences = serde_json::from_str(r#"{"toast_secs": 4}"#).unwrap();
        assert_eq!(old.theme, ThemeChoice::System);
        assert!(old.theme.is_dark(true) && !old.theme.is_dark(false));
        let dark: Preferences = serde_json::from_str(r#"{"theme": "dark"}"#).unwrap();
        assert!(dark.theme.is_dark(false));
    }

    #[test]
    fn every_background_is_saved_by_name() {
        for background in Background::ALL {
            let name = serde_json::to_string(&background).unwrap();
            assert_eq!(name, format!("\"{}\"", background.label().to_lowercase()));
        }
    }
}
