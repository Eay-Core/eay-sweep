use crate::exclusions::guard;
use async_trait::async_trait;
use std::path::{Path, PathBuf};
use sweep_application::ports::{AppError, FileOperationPort};
use sweep_domain::entities::action_plan::{ActionOperation, ActionStep};
use sweep_domain::services::safety_guard::SafetyGuard;
use sweep_domain::value_objects::exclusions::Exclusions;

/// Executes plan steps against the real filesystem. Only `Trash` is supported in Phase 1,
/// so every mutation stays recoverable from the OS Trash.
#[derive(Debug, Default, Clone)]
pub struct TrashExecutor {
    /// Folders no step may touch.
    pub exclusions: Exclusions,
}

#[async_trait]
impl FileOperationPort for TrashExecutor {
    async fn execute_step(&self, step: &ActionStep) -> Result<Option<PathBuf>, AppError> {
        if step.operation != ActionOperation::Trash {
            return Err(AppError::Io(format!(
                "{:?} is not supported yet",
                step.operation
            )));
        }
        let path = step.source_path.clone();
        // Re-check at the trust boundary: callers may bypass the use case.
        if !path.is_absolute() {
            return Err(AppError::Io(format!(
                "{} is not an absolute path",
                path.display()
            )));
        }
        SafetyGuard::validate_path(&path)?;
        guard(&self.exclusions, &path)?;
        tokio::task::spawn_blocking(move || trash_item(&path))
            .await
            .map_err(|e| AppError::Io(e.to_string()))?
    }

    async fn restore(&self, in_trash: &Path, original: &Path) -> Result<(), AppError> {
        let (from, to) = (in_trash.to_path_buf(), original.to_path_buf());
        tokio::task::spawn_blocking(move || restore_item(&from, &to))
            .await
            .map_err(|e| AppError::Io(e.to_string()))?
    }

    async fn restore_moved(&self, current_path: &Path, original: &Path) -> Result<(), AppError> {
        let (from, to) = (current_path.to_path_buf(), original.to_path_buf());
        tokio::task::spawn_blocking(move || restore_moved_item(&from, &to))
            .await
            .map_err(|e| AppError::Io(e.to_string()))?
    }
}

/// Moves a relocated item back to `original`. Validates both paths with `SafetyGuard`,
/// never overwrites an existing `original`, and best-effort removes the emptied old parent.
pub fn restore_moved_item(current_path: &Path, original: &Path) -> Result<(), AppError> {
    if !current_path.is_absolute() || !original.is_absolute() {
        return Err(refuse(current_path, original));
    }
    SafetyGuard::validate_path(current_path)?;
    SafetyGuard::validate_path(original)?;
    if original.symlink_metadata().is_ok() {
        return Err(AppError::Io(
            "something already exists at the original path".into(),
        ));
    }
    if current_path.symlink_metadata().is_err() {
        return Err(AppError::Io("moved item no longer exists".into()));
    }
    if let Some(parent) = original.parent() {
        std::fs::create_dir_all(parent).map_err(|e| AppError::Io(e.to_string()))?;
    }
    std::fs::rename(current_path, original).map_err(|e| AppError::Io(e.to_string()))?;
    if let Some(old_parent) = current_path.parent()
        && old_parent != original.parent().unwrap_or(old_parent)
        && std::fs::read_dir(old_parent)
            .map(|mut rd| rd.next().is_none())
            .unwrap_or(false)
    {
        let _ = std::fs::remove_dir(old_parent);
    }
    Ok(())
}

/// Moves `path` to the Trash and returns where it landed, so Undo can find it again.
/// On macOS this asks NSFileManager directly (the `trash` crate drops the resulting location).
fn trash_item(path: &Path) -> Result<Option<PathBuf>, AppError> {
    #[cfg(target_os = "macos")]
    if let Some(p) = path.to_str() {
        use objc2_foundation::{NSFileManager, NSString, NSURL};
        let url = NSURL::fileURLWithPath(&NSString::from_str(p));
        let mut out = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut out))
            .map_err(|e| AppError::Io(format!("{}: {e}", path.display())))?;
        return Ok(out
            .and_then(|u| u.path())
            .map(|s| PathBuf::from(s.to_string())));
    }
    if is_live_temp_dir(path) {
        return trash_temp_contents(path);
    }
    trash::delete(path).map_err(|e| AppError::Io(e.to_string()))?;
    // Recycle Bin / freedesktop: the newest entry for this path is the one just made.
    // A failed lookup only costs Undo, the file is already safely in the Trash.
    #[cfg(not(target_os = "macos"))]
    if let Ok(items) = trash::os_limited::list() {
        return Ok(items
            .into_iter()
            .filter(|i| i.original_path() == path)
            .max_by_key(|i| i.time_deleted)
            .map(|i| PathBuf::from(i.id)));
    }
    // Non-UTF-8 paths on macOS: no location, so no Undo.
    Ok(None)
}

/// True for OS user/system Temp roots that running apps always hold open locks inside.
/// For these folders we trash individual unlocked entries instead of the folder itself.
fn is_live_temp_dir(path: &Path) -> bool {
    let lower = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    lower.ends_with("/appdata/local/temp") || lower.ends_with("/windows/temp")
}

/// Moves unlocked entries inside a live Temp directory to the Trash, skipping locked ones.
fn trash_temp_contents(dir: &Path) -> Result<Option<PathBuf>, AppError> {
    let read = std::fs::read_dir(dir).map_err(|e| AppError::Io(e.to_string()))?;
    let mut moved = 0u64;
    let mut skipped = 0u64;
    let mut last_err = None;
    for entry in read.flatten() {
        let child = entry.path();
        match trash::delete(&child) {
            Ok(()) => moved += 1,
            Err(e) => {
                skipped += 1;
                last_err = Some(e.to_string());
            }
        }
    }
    if moved == 0 && skipped > 0 {
        return Err(AppError::Io(format!(
            "All {skipped} item(s) in Temp are currently in use by running apps ({})",
            last_err.unwrap_or_default()
        )));
    }
    Ok(None)
}

/// Moves an item back out of the Trash. Both paths come from the history file, so they are
/// re-checked: the source must be a live Trash entry, the target must pass
/// [`SafetyGuard`] and must not exist (nothing is ever overwritten).
fn restore_item(in_trash: &Path, original: &Path) -> Result<(), AppError> {
    if !in_trash.is_absolute() || !original.is_absolute() {
        return Err(refuse(in_trash, original));
    }
    SafetyGuard::validate_path(original)?;
    if original.symlink_metadata().is_ok() {
        return Err(AppError::Io(
            "something already exists at the original path".into(),
        ));
    }
    #[cfg(target_os = "macos")]
    {
        let inside_trash = in_trash.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some(".Trash" | ".Trashes" | "Trash")
            )
        });
        if !inside_trash {
            return Err(refuse(in_trash, original));
        }
        if in_trash.symlink_metadata().is_err() {
            return Err(AppError::Io("no longer in the Trash".into()));
        }
        if let Some(parent) = original.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::Io(e.to_string()))?;
        }
        std::fs::rename(in_trash, original).map_err(|e| AppError::Io(e.to_string()))
    }
    // The OS Trash API is the source of truth: the id must be a live Trash entry
    // that came from exactly this path.
    #[cfg(not(target_os = "macos"))]
    {
        let item = trash::os_limited::list()
            .map_err(|e| AppError::Io(e.to_string()))?
            .into_iter()
            .find(|i| i.id == in_trash.as_os_str())
            .ok_or_else(|| AppError::Io("no longer in the Trash".into()))?;
        if item.original_path() != original {
            return Err(refuse(in_trash, original));
        }
        trash::os_limited::restore_all([item]).map_err(|e| AppError::Io(e.to_string()))
    }
}

fn refuse(in_trash: &Path, original: &Path) -> AppError {
    AppError::Io(format!(
        "refusing to restore {} to {}",
        in_trash.display(),
        original.display()
    ))
}

/// Permanently empties the user's Trash. On macOS Finder does it, which works without
/// Full Disk Access (macOS asks once for permission to control Finder).
pub fn empty_trash() -> Result<(), AppError> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args(["-e", "tell application \"Finder\" to empty trash"])
            .output()
            .map_err(|e| AppError::Io(e.to_string()))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(AppError::Io(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            ))
        }
    }
    #[cfg(not(target_os = "macos"))]
    trash::os_limited::list()
        .and_then(trash::os_limited::purge_all)
        .map_err(|e| AppError::Io(e.to_string()))
}

/// The Recycle Bin of every drive as a report: one child per deleted item, named by its
/// original path and sized by walking it. Windows keeps a `$Recycle.Bin` per drive and
/// per user, so scanning a folder would show SID folders and `$R…` names instead.
#[cfg(windows)]
pub fn recycle_bin_report(
    root: &Path,
) -> Result<sweep_domain::entities::scan_report::ScanReport, AppError> {
    use sweep_domain::entities::scan_report::{ScanReport, SizedPath};
    let items = trash::os_limited::list().map_err(|e| AppError::Io(e.to_string()))?;
    let mut report = ScanReport {
        root: root.to_path_buf(),
        ..Default::default()
    };
    for item in items {
        let in_bin = PathBuf::from(&item.id);
        let is_file = in_bin.is_file();
        let (bytes, files) = if is_file {
            (in_bin.metadata().map_or(0, |m| m.len()), 1)
        } else {
            jwalk::WalkDir::new(&in_bin)
                .skip_hidden(false)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_file())
                .fold((0, 0), |(b, n), e| {
                    (b + e.metadata().map_or(0, |m| m.len()), n + 1)
                })
        };
        report.total_bytes += bytes;
        report.file_count += files;
        let sized = SizedPath {
            path: item.original_path(),
            bytes,
            is_file,
        };
        if is_file {
            report.largest_files.push(sized.clone());
        } else {
            report.dir_count += 1;
        }
        report.children.push(sized);
    }
    report.children.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    report
        .largest_files
        .sort_by_key(|s| std::cmp::Reverse(s.bytes));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_windows_live_temp_roots() {
        assert!(is_live_temp_dir(Path::new(
            r"C:\Users\DEV_Flutter\AppData\Local\Temp"
        )));
        assert!(is_live_temp_dir(Path::new(r"C:\Windows\Temp")));
        assert!(!is_live_temp_dir(Path::new(
            r"C:\Users\DEV_Flutter\.gradle\caches"
        )));
    }
    use std::path::PathBuf;
    use sweep_domain::entities::action_plan::RiskLevel;
    use uuid::Uuid;

    fn step(op: ActionOperation, p: &str) -> ActionStep {
        ActionStep {
            step_id: Uuid::new_v4(),
            operation: op,
            source_path: PathBuf::from(p),
            destination_path: None,
            risk_level: RiskLevel::Safe,
            reason: String::new(),
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn restore_moves_back_without_overwriting() {
        // Not the OS temp dir: SafetyGuard rightly refuses /var on macOS.
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/sweep-restore-{}", std::process::id()));
        let trash = base.join(".Trash");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(trash.join("a.txt"), b"x").unwrap();
        let target = base.join("docs/a.txt");

        restore_item(&trash.join("a.txt"), &target).unwrap();
        assert!(target.exists() && !trash.join("a.txt").exists());
        // Gone from the Trash now, and the target is taken anyway.
        assert!(restore_item(&trash.join("a.txt"), &target).is_err());
        std::fs::write(trash.join("b.txt"), b"y").unwrap();
        assert!(restore_item(&trash.join("b.txt"), &target).is_err());
        // Source outside any Trash folder is refused.
        assert!(restore_item(&base.join("docs/a.txt"), &base.join("c.txt")).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// Touches the real Trash: run by hand with `cargo test -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn trash_reports_location_and_restores() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/sweep-trash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("eay-sweep-undo-test.txt");
        std::fs::write(&file, b"undo me").unwrap();
        let in_trash = trash_item(&file).unwrap().expect("location");
        assert!(in_trash.exists() && !file.exists());
        restore_item(&in_trash, &file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"undo me");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn restore_moved_reverts_and_never_overwrites() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/sweep-restore-moved-{}",
            std::process::id()
        ));
        let orig = base.join("report.pdf");
        let moved_dir = base.join("Documents");
        let moved = moved_dir.join("report.pdf");
        std::fs::create_dir_all(&moved_dir).unwrap();
        std::fs::write(&moved, b"hello").unwrap();

        restore_moved_item(&moved, &orig).unwrap();
        assert!(orig.exists() && !moved.exists());
        assert!(
            !moved_dir.exists(),
            "empty destination folder should be pruned"
        );

        // Refuses to overwrite an existing original.
        std::fs::create_dir_all(&moved_dir).unwrap();
        std::fs::write(&moved, b"new").unwrap();
        assert!(restore_moved_item(&moved, &orig).is_err());

        std::fs::remove_dir_all(&base).unwrap();
    }

    #[tokio::test]
    async fn never_trashes_the_parent_of_an_excluded_folder() {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("sweep-excluded-{}", Uuid::new_v4()));
        let junk = base.join("node_modules");
        std::fs::create_dir_all(junk.join("keep")).unwrap();
        let ex = TrashExecutor {
            exclusions: Exclusions::new([junk.join("keep")]),
        };
        let res = ex
            .execute_step(&step(ActionOperation::Trash, junk.to_str().unwrap()))
            .await;
        let still_there = junk.join("keep").is_dir();
        std::fs::remove_dir_all(&base).unwrap();
        assert!(res.is_err() && still_there);
    }

    #[tokio::test]
    async fn rejects_unsupported_relative_and_protected_paths() {
        let ex = TrashExecutor::default();
        assert!(
            ex.execute_step(&step(ActionOperation::Move, "/Users/a/x"))
                .await
                .is_err()
        );
        assert!(
            ex.execute_step(&step(ActionOperation::Trash, "x/node_modules"))
                .await
                .is_err()
        );
        assert!(matches!(
            ex.execute_step(&step(
                ActionOperation::Trash,
                if cfg!(windows) {
                    r"C:\Users\a\.ssh\id"
                } else {
                    "/Users/a/.ssh/id"
                }
            ))
            .await,
            Err(AppError::Domain(_))
        ));
    }
}
