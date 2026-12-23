//! The exclusion list on disk, and the check every cleanup passes before touching a path.

use crate::fs_util::write_atomic;
use std::path::{Path, PathBuf};
use sweep_application::ports::AppError;
use sweep_domain::value_objects::exclusions::Exclusions;

/// The app's data folder: `~/Library/Application Support/eay-sweep` on macOS, `%APPDATA%` on
/// Windows, the XDG data dir elsewhere.
pub fn app_data_dir() -> Option<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
    };
    let dir = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(home()?.join(".local/share")))?
    };
    Some(dir.join("eay-sweep"))
}

/// Where the desktop app and the MCP server keep the list.
pub fn exclusions_file() -> Option<PathBuf> {
    app_data_dir().map(|d| d.join("exclusions.json"))
}

/// Reads the list. No file means nothing is excluded; an unreadable one is an error, because
/// treating it as empty would drop the protection without anyone noticing.
pub fn load_exclusions(path: &Path) -> Result<Exclusions, String> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Exclusions::default()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn save_exclusions(path: &Path, list: &Exclusions) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(list).map_err(|e| e.to_string())?;
    write_atomic(path, &json).map_err(|e| format!("{}: {e}", path.display()))
}

/// Refuses `path` when changing it would touch an excluded folder, also through a link or
/// another spelling of the same folder.
pub fn guard(list: &Exclusions, path: &Path) -> Result<(), AppError> {
    if list.is_empty() {
        return Ok(());
    }
    let mut blocked = list.blocks(path);
    if !blocked && let Ok(real) = std::fs::canonicalize(path) {
        let real_list = Exclusions::new(
            list.folders()
                .iter()
                .filter_map(|f| std::fs::canonicalize(f).ok()),
        );
        blocked = list.blocks(&real) || real_list.blocks(&real);
    }
    if blocked {
        return Err(AppError::Io(
            "it is, or contains, a folder on your exclusion list".into(),
        ));
    }
    Ok(())
}

/// Refuses to scan a folder that is itself excluded.
pub fn ensure_scannable(list: &Exclusions, root: &Path) -> Result<(), AppError> {
    if list.contains(root) {
        return Err(AppError::Io(format!(
            "{} is on your exclusion list",
            root.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_round_trips_and_damage_is_an_error() {
        let dir = std::env::temp_dir().join(format!("sweep-excl-{}", uuid::Uuid::new_v4()));
        let file = dir.join("exclusions.json");
        assert_eq!(load_exclusions(&file), Ok(Exclusions::default()));
        let list = Exclusions::new([dir.join("keep")]);
        save_exclusions(&file, &list).unwrap();
        assert_eq!(load_exclusions(&file), Ok(list));
        std::fs::write(&file, b"[broken").unwrap();
        assert!(load_exclusions(&file).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn guard_blocks_parents_contents_and_links() {
        let dir = std::env::temp_dir().join(format!("sweep-guard-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("target/keep/in")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let list = Exclusions::new([dir.join("target").join("keep")]);
        assert!(guard(&list, &dir.join("target")).is_err());
        assert!(guard(&list, &dir.join("target/keep/in")).is_err());
        assert!(guard(&list, &dir.join("other")).is_ok());
        assert!(guard(&Exclusions::default(), &dir).is_ok());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("target"), dir.join("alias")).unwrap();
            assert!(guard(&list, &dir.join("alias/keep/in")).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
