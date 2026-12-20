//! Fast cancellable directory indexer producing a [`FileIndex`] with bottom-up folder sizes.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::UNIX_EPOCH;
use sweep_application::ports::AppError;
use sweep_domain::entities::file_index::{FileIndex, IndexEntry};

/// Safety cap so indexing an entire home/system drive stays snappy in memory.
pub const MAX_INDEX_ENTRIES: usize = 200_000;

/// Recursively builds an in-memory [`FileIndex`] under `root` with accurate folder sizes.
pub fn build_index(
    root: &Path,
    progress: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<FileIndex, AppError> {
    if !root.is_dir() {
        return Err(AppError::Io(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    progress.store(0, Ordering::Relaxed);
    let mut entries = Vec::with_capacity(1024);
    let mut truncated = false;
    let (root_size, _) = walk(root, progress, cancel, &mut entries, &mut truncated);
    if cancel.load(Ordering::Relaxed) {
        return Err(AppError::Io("indexing cancelled".into()));
    }
    Ok(FileIndex::new(
        root.to_path_buf(),
        root_size,
        entries,
        truncated,
    ))
}

fn walk(
    dir: &Path,
    progress: &AtomicU64,
    cancel: &AtomicBool,
    out: &mut Vec<IndexEntry>,
    truncated: &mut bool,
) -> (u64, u32) {
    if cancel.load(Ordering::Relaxed) || *truncated {
        return (0, 0);
    }
    let Ok(read) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut total = 0u64;
    let mut count = 0u32;
    for entry in read.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return (total, count);
        }
        if out.len() >= MAX_INDEX_ENTRIES {
            *truncated = true;
            return (total, count);
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        count = count.saturating_add(1);
        progress.fetch_add(1, Ordering::Relaxed);
        let path = entry.path();
        if kind.is_dir() {
            // Never crawl virtual/system mount trees that stall or loop.
            if matches!(
                path.to_str(),
                Some("/dev" | "/proc" | "/sys" | "/System/Volumes" | "/Volumes")
            ) {
                continue;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            let (dir_size, direct_children) = walk(&path, progress, cancel, out, truncated);
            if out.len() < MAX_INDEX_ENTRIES {
                out.push(IndexEntry::new(
                    path,
                    dir_size,
                    modified,
                    true,
                    direct_children,
                ));
            }
            total = total.saturating_add(dir_size);
        } else if kind.is_file() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let size = disk_size(&meta);
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64);
            total = total.saturating_add(size);
            out.push(IndexEntry::new(path, size, modified, false, 0));
        }
    }
    (total, count)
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
