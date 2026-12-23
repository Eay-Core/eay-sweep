//! Clutter scanner (screenshots, empty folders, zero-byte files, broken symlinks) and file-manager reveal.

use std::fs;
use std::path::Path;
use sweep_domain::entities::clutter::{ClutterItem, ClutterKind};
use sweep_domain::value_objects::exclusions::Exclusions;

const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "Library",
    ".venv",
    "venv",
    "DerivedData",
];

const KEEP_ZERO_BYTE_NAMES: &[&str] = &[".gitkeep", ".keep", "__init__.py", ".env", ".nomedia"];

const MAX_ITEMS: usize = 500;

/// Scans `root` for harmless clutter while skipping build/VCS/library trees and marker files.
pub fn scan_clutter(root: &Path, exclusions: &Exclusions) -> Vec<ClutterItem> {
    let mut items = Vec::new();
    if !exclusions.contains(root) {
        walk_clutter(root, root, exclusions, &mut items);
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.size_bytes));
    items
}

fn walk_clutter(root: &Path, dir: &Path, exclusions: &Exclusions, out: &mut Vec<ClutterItem>) {
    if out.len() >= MAX_ITEMS {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut has_entries = false;
    for entry in rd.flatten() {
        has_entries = true;
        if out.len() >= MAX_ITEMS {
            return;
        }
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Ok(sym_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let ft = sym_meta.file_type();

        if ft.is_symlink() {
            if !path.exists() {
                out.push(ClutterItem {
                    kind: ClutterKind::BrokenSymlink,
                    path,
                    size_bytes: 0,
                    detail: "Dangling symbolic link".into(),
                });
            }
            continue;
        }

        if ft.is_dir() {
            if SKIP_DIRS.contains(&file_name.as_str()) || exclusions.contains(&path) {
                continue;
            }
            walk_clutter(root, &path, exclusions, out);
            continue;
        }

        if ft.is_file() {
            let size = sym_meta.len();
            if is_screenshot_name(&file_name) {
                out.push(ClutterItem {
                    kind: ClutterKind::Screenshot,
                    path,
                    size_bytes: size,
                    detail: "Screenshot image".into(),
                });
            } else if size == 0 && !is_kept_zero_byte(&file_name) {
                out.push(ClutterItem {
                    kind: ClutterKind::ZeroByteFile,
                    path,
                    size_bytes: 0,
                    detail: "Empty 0-byte file".into(),
                });
            }
        }
    }

    if !has_entries && dir != root && out.len() < MAX_ITEMS {
        out.push(ClutterItem {
            kind: ClutterKind::EmptyFolder,
            path: dir.to_path_buf(),
            size_bytes: 0,
            detail: "Contains no files or subfolders".into(),
        });
    }
}

fn is_screenshot_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let is_image = lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".heic");
    if !is_image {
        return false;
    }
    lower.starts_with("screenshot")
        || lower.starts_with("screen shot")
        || lower.starts_with("clean shot")
        || lower.starts_with("cleanshot")
        || lower.starts_with("tangkapan layar")
}

fn is_kept_zero_byte(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    KEEP_ZERO_BYTE_NAMES.contains(&lower.as_str())
}

/// Reveals `path` in Finder (macOS), Explorer (Windows), or the default file manager (Linux).
pub fn reveal_in_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Could not reveal {}", path.display()))
        }
    }
    #[cfg(target_os = "windows")]
    {
        // explorer.exe often exits with code 1 even on success when handing off to
        // the existing shell window, so spawn without blocking on its exit code.
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", path.display()))
            .spawn()
            .map_err(|e| format!("Could not reveal {}: {e}", path.display()))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let status = std::process::Command::new("xdg-open")
            .arg(target)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("Could not reveal {}", target.display()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use uuid::Uuid;

    #[test]
    fn detects_clutter_and_skips_marker_files() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("sweep-clutter-{}", Uuid::new_v4()));
        fs::create_dir_all(base.join("empty_dir")).unwrap();
        fs::create_dir_all(base.join("node_modules/nested_empty")).unwrap();
        fs::write(base.join("Screenshot 2026-12-20.png"), b"12345").unwrap();
        fs::write(base.join("scratch.txt"), b"").unwrap();
        fs::write(base.join(".gitkeep"), b"").unwrap();
        fs::write(base.join("__init__.py"), b"").unwrap();
        fs::write(base.join(".env"), b"").unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("does_not_exist"), base.join("broken_link")).unwrap();

        let items = scan_clutter(&base, &Exclusions::default());
        let empty = scan_clutter(&base, &Exclusions::new([base.join("empty_dir")]));
        let _ = fs::remove_dir_all(&base);

        assert!(items.iter().any(|i| i.kind == ClutterKind::Screenshot));
        assert!(items.iter().any(|i| i.kind == ClutterKind::EmptyFolder));
        assert!(!empty.iter().any(|i| i.kind == ClutterKind::EmptyFolder));
        assert!(
            items.iter().any(|i| i.kind == ClutterKind::ZeroByteFile
                && i.path.file_name().unwrap() == "scratch.txt")
        );
        assert!(!items.iter().any(|i| {
            matches!(
                i.path.file_name().and_then(|n| n.to_str()),
                Some(".gitkeep" | "__init__.py" | ".env")
            )
        }));
        assert!(
            !items
                .iter()
                .any(|i| i.path.to_string_lossy().contains("node_modules"))
        );
        #[cfg(unix)]
        assert!(items.iter().any(|i| i.kind == ClutterKind::BrokenSymlink));
    }
}
