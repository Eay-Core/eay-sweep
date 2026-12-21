//! Lists installed desktop apps and their matching cache/data leftover paths.

use crate::git_repos::dir_size;
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use sweep_domain::entities::apps::{AppLeftover, InstalledApp};

/// Scans standard application directories for the current OS and locates matching leftovers.
pub fn scan_installed_apps() -> Vec<InstalledApp> {
    let mut apps = discover_apps();
    apps.par_iter_mut().for_each(|app| {
        app.app_bytes = dir_size_or_file(&app.app_path);
        app.leftovers = find_leftovers(app);
        app.leftovers.sort_by_key(|b| std::cmp::Reverse(b.bytes));
    });
    apps.sort_by_key(|b| std::cmp::Reverse(b.total_bytes()));
    apps
}

fn dir_size_or_file(path: &Path) -> u64 {
    if path.is_dir() {
        dir_size(path)
    } else {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn discover_apps() -> Vec<InstalledApp> {
    #[cfg(target_os = "macos")]
    {
        let mut out = Vec::new();
        let mut roots = vec![PathBuf::from("/Applications")];
        if let Some(h) = home_dir() {
            roots.push(h.join("Applications"));
        }
        for root in roots {
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("app") {
                    continue;
                }
                let fallback_name = p
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let plist = fs::read_to_string(p.join("Contents/Info.plist")).unwrap_or_default();
                let bundle_id = plist_string(&plist, "CFBundleIdentifier");
                let version = plist_string(&plist, "CFBundleShortVersionString");
                let name = plist_string(&plist, "CFBundleDisplayName")
                    .or_else(|| plist_string(&plist, "CFBundleName"))
                    .unwrap_or(fallback_name);
                if name.is_empty() {
                    continue;
                }
                out.push(InstalledApp {
                    name,
                    bundle_id,
                    version,
                    app_path: p,
                    app_bytes: 0,
                    leftovers: Vec::new(),
                });
            }
        }
        out
    }

    #[cfg(windows)]
    {
        let mut out = Vec::new();
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let programs = local.join("Programs");
            if let Ok(rd) = fs::read_dir(&programs) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().into_owned();
                    out.push(InstalledApp {
                        name,
                        bundle_id: None,
                        version: None,
                        app_path: p,
                        app_bytes: 0,
                        leftovers: Vec::new(),
                    });
                }
            }
        }
        out
    }

    #[cfg(all(not(target_os = "macos"), not(windows)))]
    {
        let mut out = Vec::new();
        let mut roots = vec![PathBuf::from("/usr/share/applications")];
        if let Some(h) = home_dir() {
            roots.push(h.join(".local/share/applications"));
        }
        for root in roots {
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let text = fs::read_to_string(&p).unwrap_or_default();
                let name = text
                    .lines()
                    .find_map(|l| l.strip_prefix("Name="))
                    .map(str::trim)
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                out.push(InstalledApp {
                    name,
                    bundle_id: p.file_stem().map(|s| s.to_string_lossy().into_owned()),
                    version: None,
                    app_path: p,
                    app_bytes: 0,
                    leftovers: Vec::new(),
                });
            }
        }
        out
    }
}

fn find_leftovers(app: &InstalledApp) -> Vec<AppLeftover> {
    let mut keys: Vec<String> = Vec::new();
    let norm_name = app.name.to_lowercase();
    if norm_name.len() >= 3 {
        keys.push(norm_name);
    }
    if let Some(bid) = &app.bundle_id {
        let low = bid.to_lowercase();
        if low.len() >= 4 {
            keys.push(low);
        }
    }
    if keys.is_empty() {
        return Vec::new();
    }

    let mut roots: Vec<(&str, PathBuf)> = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(h) = home_dir() {
        let lib = h.join("Library");
        roots.extend([
            ("Cache", lib.join("Caches")),
            ("App Support", lib.join("Application Support")),
            ("Preferences", lib.join("Preferences")),
            ("Logs", lib.join("Logs")),
            ("Saved State", lib.join("Saved Application State")),
            ("HTTP Storage", lib.join("HTTPStorages")),
            ("WebKit", lib.join("WebKit")),
        ]);
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            roots.push(("LocalAppData", local));
        }
        if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
            roots.push(("AppData", roaming));
        }
    }
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    if let Some(h) = home_dir() {
        roots.extend([
            ("Cache", h.join(".cache")),
            ("Config", h.join(".config")),
            ("Data", h.join(".local/share")),
        ]);
    }

    let mut out = Vec::new();
    for (kind, root) in roots {
        let Ok(rd) = fs::read_dir(&root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p == app.app_path {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().to_lowercase();
            let stem = file_name
                .strip_suffix(".plist")
                .or_else(|| file_name.strip_suffix(".savedstate"))
                .unwrap_or(&file_name);
            let matched = keys.iter().any(|k| stem == k || file_name == *k);
            if !matched {
                continue;
            }
            let bytes = dir_size_or_file(&p);
            out.push(AppLeftover {
                path: p,
                kind: kind.to_string(),
                bytes,
            });
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn plist_string(xml: &str, key: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)? + needle.len();
    let rest = xml[start..].trim_start();
    let val_start = rest.strip_prefix("<string>")?;
    let end = val_start.find("</string>")?;
    let value = val_start[..end].trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    #[test]
    fn extracts_plist_keys() {
        let sample = r#"
        <dict>
          <key>CFBundleIdentifier</key>
          <string>com.example.App</string>
          <key>CFBundleShortVersionString</key>
          <string>1.2.3</string>
        </dict>"#;
        assert_eq!(
            super::plist_string(sample, "CFBundleIdentifier").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(
            super::plist_string(sample, "CFBundleShortVersionString").as_deref(),
            Some("1.2.3")
        );
    }
}
