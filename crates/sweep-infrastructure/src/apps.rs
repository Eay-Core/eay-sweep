//! Lists installed desktop apps and their matching cache/data leftover paths.

use crate::git_repos::dir_size;
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use sweep_domain::entities::apps::{AppLeftover, InstalledApp};

/// Scans standard application directories for the current OS and locates matching leftovers.
pub fn scan_installed_apps() -> Vec<InstalledApp> {
    let mut apps = discover_apps();
    let leftovers = find_leftovers(&apps, &leftover_roots());
    apps.par_iter_mut()
        .zip(leftovers)
        .for_each(|(app, mut leftovers)| {
            app.app_bytes = dir_size_or_file(&app.app_path);
            leftovers
                .par_iter_mut()
                .for_each(|l| l.bytes = dir_size_or_file(&l.path));
            leftovers.sort_by_key(|l| std::cmp::Reverse(l.bytes));
            app.leftovers = leftovers;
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
        let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
        // Also one folder down, such as `Utilities`.
        let subfolders: Vec<PathBuf> = roots
            .iter()
            .filter_map(|r| fs::read_dir(r).ok())
            .flat_map(|rd| rd.flatten())
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !is_app(&e.path()))
            .map(|e| e.path())
            .collect();
        roots.extend(subfolders);
        for root in roots {
            let Ok(rd) = fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                let p = entry.path();
                // Safari is a link to a part of macOS.
                if !is_app(&p) || entry.file_type().is_ok_and(|t| t.is_symlink()) {
                    continue;
                }
                let fallback_name = p
                    .file_stem()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let plist = read_plist(&p.join("Contents/Info.plist"));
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

/// The folders where apps keep files, and what those are.
fn leftover_roots() -> Vec<(&'static str, PathBuf)> {
    let mut roots = Vec::new();
    #[cfg(target_os = "macos")]
    if let Some(h) = home_dir() {
        let lib = h.join("Library");
        roots.extend([
            ("Cache", lib.join("Caches")),
            ("App Support", lib.join("Application Support")),
            ("Container", lib.join("Containers")),
            ("Group container", lib.join("Group Containers")),
            ("Preferences", lib.join("Preferences")),
            ("Preferences", lib.join("Preferences/ByHost")),
            ("Scripts", lib.join("Application Scripts")),
            ("Login agent", lib.join("LaunchAgents")),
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

    roots
}

/// Folders that hold those of several apps of one company.
const VENDORS: [&str; 4] = ["Google", "BraveSoftware", "Microsoft", "JetBrains"];

/// For each of `apps`, what is left of it in `roots`. Sizes are not filled in.
fn find_leftovers(apps: &[InstalledApp], roots: &[(&str, PathBuf)]) -> Vec<Vec<AppLeftover>> {
    let mut out = vec![Vec::new(); apps.len()];
    let entries = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
    for (kind, root) in roots {
        for entry in entries(root) {
            let name = entry.file_name().to_string_lossy().into_owned();
            let found = if VENDORS.contains(&name.as_str()) {
                entries(&entry.path())
                    .map(|e| {
                        let owner = owner_in_vendor(&name, &e.file_name().to_string_lossy(), apps);
                        (e.path(), owner)
                    })
                    .collect()
            } else {
                vec![(entry.path(), owner(&name, apps))]
            };
            for (path, owner) in found {
                if let Some(i) = owner
                    && path != apps[i].app_path
                {
                    out[i].push(AppLeftover {
                        path,
                        kind: kind.to_string(),
                        bytes: 0,
                    });
                }
            }
        }
    }
    out
}

/// The one app with the best score. Nobody when two fit equally well: they share the data.
fn best(apps: &[InstalledApp], score: impl Fn(&InstalledApp) -> usize) -> Option<usize> {
    let scores: Vec<usize> = apps.iter().map(score).collect();
    let top = scores.iter().copied().max().filter(|s| *s > 0)?;
    let mut fits = (0..scores.len()).filter(|i| scores[*i] == top);
    fits.next().filter(|_| fits.next().is_none())
}

/// The app that a file or folder called `entry` belongs to: one named after the app, its ID or
/// something below its ID, such as `com.hnc.Discord.ShipIt`.
fn owner(entry: &str, apps: &[InstalledApp]) -> Option<usize> {
    // Group containers start with `group.` or the ID of the team.
    let entry = match entry.split_once('.') {
        Some(("group", rest)) => rest,
        Some((team, rest)) if is_team_id(team) => rest,
        _ => entry,
    };
    let exact = entry;
    let entry = entry.to_lowercase();
    let stem = entry
        .strip_suffix(".plist")
        .or_else(|| entry.strip_suffix(".savedstate"))
        .unwrap_or(&entry);
    best(apps, |app| {
        let id = app.bundle_id.as_deref().unwrap_or_default();
        // `com.example` can be a whole company, and `com.google.chrome.for.testing` is not below
        // `com.google.Chrome`.
        let below = id.matches('.').count() >= 2
            && exact.strip_prefix(id).is_some_and(|r| r.starts_with('.'));
        if id.len() >= 4 && (stem == id.to_lowercase() || below) {
            // The longest ID wins: `com.google.Chrome.canary` has its own app.
            1 + id.len()
        } else {
            usize::from(app.name.len() >= 3 && [stem, &entry].contains(&&*app.name.to_lowercase()))
        }
    })
}

/// Like [`owner`] for `folder` in the folder of a company: `Google/Chrome` is Google Chrome and
/// `Google/AndroidStudio2026.1` is Android Studio.
fn owner_in_vendor(vendor: &str, folder: &str, apps: &[InstalledApp]) -> Option<usize> {
    let squash = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let folder = squash(folder.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'));
    let full = squash(vendor) + &folder;
    best(apps, |app| {
        let name = squash(&app.name);
        usize::from(folder.len() >= 3 && (name == folder || name == full))
    })
}

fn is_team_id(s: &str) -> bool {
    s.len() == 10
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// A property list as XML text. Many apps ship it in the binary format.
#[cfg(target_os = "macos")]
fn read_plist(path: &Path) -> String {
    let bytes = fs::read(path).unwrap_or_default();
    if !bytes.starts_with(b"bplist") {
        return String::from_utf8_lossy(&bytes).into_owned();
    }
    std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "xml1", "-o", "-", "--"])
        .arg(path)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn plist_string(xml: &str, key: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)? + needle.len();
    let rest = xml[start..].trim_start();
    let val_start = rest.strip_prefix("<string>")?;
    let end = val_start.find("</string>")?;
    let value = val_start[..end]
        // WhatsApp starts its name with an invisible mark.
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{200e}')
        .replace("&amp;", "&");
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, id: &str) -> InstalledApp {
        InstalledApp {
            name: name.into(),
            bundle_id: Some(id.into()),
            version: None,
            app_path: PathBuf::from(format!("/Applications/{name}.app")),
            app_bytes: 0,
            leftovers: Vec::new(),
        }
    }

    #[test]
    fn leftovers_go_to_the_one_app_they_belong_to() {
        let apps = [
            app("Google Chrome", "com.google.Chrome"),
            app("Google Chrome Canary", "com.google.Chrome.canary"),
            app("Discord", "com.hnc.Discord"),
            app("Android Studio", "com.google.android.studio"),
            app("Tool", "com.example"),
            // Two copies of one app.
            app("Notes A", "org.acme.notes"),
            app("Notes B", "org.acme.notes"),
        ];
        let of = |entry: &str| owner(entry, &apps).map(|i| apps[i].name.as_str());
        for entry in [
            "discord",
            "com.hnc.Discord",
            "com.hnc.Discord.plist",
            "com.hnc.Discord.savedState",
            "com.hnc.Discord.ShipIt",
            "com.hnc.Discord.1B2C.plist",
            "group.com.hnc.Discord",
            "AB12CD34EF.com.hnc.Discord.shared",
        ] {
            assert_eq!(of(entry), Some("Discord"), "{entry}");
        }
        assert_eq!(of("com.google.Chrome.helper"), Some("Google Chrome"));
        assert_eq!(of("com.google.Chrome.canary"), Some("Google Chrome Canary"));
        assert_eq!(of("com.example.plist"), Some("Tool"));
        for entry in [
            "com.example.other",
            "com.hnc.DiscordPTB",
            "com.google.Keystone",
            "com.google.chrome.for.testing.plist",
            "Discord Backup",
            "org.acme.notes",
        ] {
            assert_eq!(of(entry), None, "{entry}");
        }
        let vendor = |v: &str, f: &str| owner_in_vendor(v, f, &apps).map(|i| apps[i].name.as_str());
        assert_eq!(vendor("Google", "Chrome"), Some("Google Chrome"));
        assert_eq!(
            vendor("Google", "AndroidStudio2026.1.1"),
            Some("Android Studio")
        );
        assert_eq!(vendor("Google", "Chrome for Testing"), None);
        assert_eq!(vendor("Google", "2026"), None);
    }

    #[test]
    fn a_vendor_folder_is_never_a_leftover_itself() {
        let lib = std::env::temp_dir().join(format!("sweep-apps-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(lib.join("Google/Chrome")).unwrap();
        fs::create_dir_all(lib.join("Google/RLZ")).unwrap();
        let apps = [
            app("Google", "com.google.app"),
            app("Google Chrome", "com.google.Chrome"),
        ];
        let found = find_leftovers(&apps, &[("Cache", lib.clone())]);
        fs::remove_dir_all(&lib).unwrap();
        assert!(found[0].is_empty());
        assert_eq!(found[1].len(), 1);
        assert_eq!(found[1][0].path, lib.join("Google/Chrome"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn reads_binary_plists() {
        let file = std::env::temp_dir().join(format!("sweep-{}.plist", uuid::Uuid::new_v4()));
        let xml = "<plist version=\"1.0\"><dict><key>CFBundleName</key><string>\u{200e}A &amp; B</string></dict></plist>";
        fs::write(&file, xml).unwrap();
        let ok = std::process::Command::new("/usr/bin/plutil")
            .args(["-convert", "binary1"])
            .arg(&file)
            .status();
        assert!(ok.unwrap().success() && fs::read(&file).unwrap().starts_with(b"bplist"));
        let name = plist_string(&read_plist(&file), "CFBundleName");
        fs::remove_file(&file).unwrap();
        assert_eq!(name.as_deref(), Some("A & B"));
    }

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
            plist_string(sample, "CFBundleIdentifier").as_deref(),
            Some("com.example.App")
        );
        assert_eq!(
            plist_string(sample, "CFBundleShortVersionString").as_deref(),
            Some("1.2.3")
        );
    }
}
