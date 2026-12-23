//! Fast cancellable directory indexer producing a [`FileIndex`] with bottom-up folder sizes.

use crate::exclusions::ensure_scannable;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::UNIX_EPOCH;
use sweep_application::ports::AppError;
use sweep_domain::entities::file_index::{FileIndex, IndexBuilder};
use sweep_domain::value_objects::exclusions::Exclusions;

/// Entries listed at most. Beyond it folder sizes stay complete, but items are not searchable.
pub const MAX_INDEX_ENTRIES: usize = 2_000_000;

/// Recursively builds a [`FileIndex`] under `root`, skipping excluded folders.
pub fn build_index(
    root: &Path,
    exclusions: &Exclusions,
    progress: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<FileIndex, AppError> {
    if !root.is_dir() {
        return Err(AppError::Io(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    ensure_scannable(exclusions, root)?;
    progress.store(0, Ordering::Relaxed);
    let mut out = IndexBuilder::new(root.to_path_buf(), MAX_INDEX_ENTRIES);
    walk(root, exclusions, progress, cancel, &mut out);
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::Io("indexing cancelled".into()));
    }
    Ok(out.finish())
}

fn walk(
    dir: &Path,
    exclusions: &Exclusions,
    progress: &AtomicU64,
    cancel: &AtomicBool,
    out: &mut IndexBuilder,
) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        let modified = |meta: &fs::Metadata| {
            meta.modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64)
        };
        let name = entry.file_name();
        if kind.is_dir() {
            let path = entry.path();
            // Never crawl virtual/system mount trees that stall or loop.
            if crate::scanner::is_virtual_mount(&path) || exclusions.contains(&path) {
                continue;
            }
            progress.fetch_add(1, Ordering::Relaxed);
            out.begin_dir(name.to_str(), entry.metadata().map_or(0, |m| modified(&m)));
            walk(&path, exclusions, progress, cancel, out);
            out.end_dir();
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            progress.fetch_add(1, Ordering::Relaxed);
            out.push_file(name.to_str(), disk_size(&meta), modified(&meta));
        }
    }
}

#[cfg(unix)]
fn disk_size(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks().saturating_mul(512)
}

#[cfg(not(unix))]
fn disk_size(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_a_tree_without_excluded_folders() {
        let root = std::env::temp_dir().join(format!("sweep-indexer-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("docs/deep")).unwrap();
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(root.join("docs/deep/a.txt"), vec![1u8; 9000]).unwrap();
        fs::write(root.join("private/secret.txt"), b"x").unwrap();
        let list = Exclusions::new([root.join("private")]);
        let (progress, cancel) = (AtomicU64::new(0), AtomicBool::new(false));
        let index = build_index(&root, &list, &progress, &cancel).unwrap();
        let refused = build_index(&root.join("private"), &list, &progress, &cancel);
        cancel.store(true, Ordering::Relaxed);
        let cancelled = build_index(&root, &list, &progress, &cancel);
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(index.len(), 3);
        assert!(index.search("secret", 10).is_empty());
        let docs = index.entry(&root.join("docs")).unwrap();
        assert!(docs.size >= 9000 && docs.size == index.total_size());
        assert!(refused.is_err() && cancelled.is_err());
    }
}
