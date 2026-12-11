use async_trait::async_trait;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use sweep_application::ports::{AppError, FileScannerPort, ScannedFile};
use sweep_application::use_cases::analyze_disk::DirSummary;

/// Parallel directory scanner. Symlinks are not followed; unreadable entries are skipped.
/// Sizes are what files occupy on disk (sparse files count their allocated blocks, hard
/// links count once), so totals match what cleaning can actually free.
#[derive(Default, Clone)]
pub struct JwalkScanner {
    /// Entries visited so far in the current scan, for live progress in the UI.
    pub progress: Arc<AtomicU64>,
    /// Set to abort a running [`FileScannerPort::summarize_directory`]; the caller resets it.
    pub cancel: Arc<AtomicBool>,
}

#[async_trait]
impl FileScannerPort for JwalkScanner {
    async fn scan_directory(&self, root: &Path) -> Result<Vec<ScannedFile>, AppError> {
        ensure_dir(root)?;
        let root = root.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let seen = Mutex::new(HashSet::new());
            jwalk::WalkDir::new(&root)
                .skip_hidden(false)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.depth > 0)
                .filter_map(|e| {
                    let meta = e.metadata().ok()?;
                    Some(ScannedFile {
                        path: e.path(),
                        size: if meta.is_dir() {
                            0
                        } else {
                            disk_size(&meta, &seen)
                        },
                        modified_unix: meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs() as i64),
                        is_dir: meta.is_dir(),
                    })
                })
                .collect()
        })
        .await
        .map_err(|e| AppError::Io(e.to_string()))
    }

    fn summarize_directory(&self, root: &Path, top_files: usize) -> Result<DirSummary, AppError> {
        ensure_dir(root)?;
        self.progress.store(0, Ordering::Relaxed);
        let ctx = Ctx {
            top: top_files,
            progress: &self.progress,
            cancel: &self.cancel,
            seen_links: Mutex::new(HashSet::new()),
        };
        let sum = summarize(root, DirSummary::root(top_files), &ctx);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(AppError::Io("scan cancelled".into()));
        }
        Ok(sum)
    }
}

struct Ctx<'a> {
    top: usize,
    progress: &'a AtomicU64,
    cancel: &'a AtomicBool,
    /// (device, inode) of multiply-linked files already counted.
    seen_links: Mutex<HashSet<(u64, u64)>>,
}

fn ensure_dir(root: &Path) -> Result<(), AppError> {
    if root.is_dir() {
        Ok(())
    } else {
        Err(AppError::Io(format!(
            "{} is not a directory",
            root.display()
        )))
    }
}

/// Bytes a file occupies on disk; 0 for repeat sightings of a hard-linked inode.
#[cfg(unix)]
fn disk_size(meta: &fs::Metadata, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if meta.nlink() > 1 {
        let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        if !seen.insert((meta.dev(), meta.ino())) {
            return 0;
        }
    }
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn disk_size(meta: &fs::Metadata, _seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    meta.len()
}

/// Reads `dir`, adds its files (all before any subdirectory, as [`DirSummary`] requires),
/// then folds its subdirectories in parallel (rayon work
/// stealing). Only per-directory summaries are alive at any time, never the file list.
fn summarize(dir: &Path, mut sum: DirSummary, ctx: &Ctx) -> DirSummary {
    if ctx.cancel.load(Ordering::Relaxed) {
        return sum;
    }
    let Ok(read) = fs::read_dir(dir) else {
        sum.add_unreadable(dir.to_path_buf());
        return sum;
    };
    let mut subdirs = Vec::new();
    for entry in read.flatten() {
        ctx.progress.fetch_add(1, Ordering::Relaxed);
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            subdirs.push(entry.path());
            continue;
        }
        // DirEntry::metadata does not follow symlinks, so a link counts as itself.
        let size = entry
            .metadata()
            .map_or(0, |m| disk_size(&m, &ctx.seen_links));
        let name = entry.file_name();
        sum.add_file(&name.to_string_lossy(), size, || entry.path());
    }
    let kids = subdirs
        .into_par_iter()
        .fold(
            || sum.sibling(),
            |mut acc, path| {
                let child = summarize(&path, DirSummary::new(ctx.top), ctx);
                acc.add_dir(path, child);
                acc
            },
        )
        .reduce(|| sum.sibling(), DirSummary::merge);
    sum.merge(kids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("sweep-{tag}-{}", std::process::id()));
        fs::create_dir_all(root.join("a/node_modules/x/node_modules")).unwrap();
        fs::write(root.join("a/node_modules/x/index.js"), [1u8; 10]).unwrap();
        fs::write(root.join("a/node_modules/x/node_modules/y.js"), [1u8; 4]).unwrap();
        fs::write(root.join("b.txt"), [1u8; 3]).unwrap();
        root
    }

    #[test]
    fn summarizes_tree_with_junk() {
        let root = temp_tree("scan");
        let scanner = JwalkScanner::default();
        let r = scanner
            .summarize_directory(&root, 10)
            .unwrap()
            .into_report(root.clone());
        let flat = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(scanner.scan_directory(&root));
        fs::remove_dir_all(&root).unwrap();

        // On-disk sizes are whole blocks, so only check consistency, not byte counts.
        assert_eq!((r.file_count, r.dir_count), (3, 4));
        assert!(r.total_bytes > 0);
        assert_eq!(r.children.len(), 2);
        assert_eq!(r.junk.len(), 1);
        assert!(r.junk[0].bytes > 0 && r.junk[0].bytes < r.total_bytes);
        assert_eq!(scanner.progress.load(Ordering::Relaxed), 7);
        assert_eq!(flat.unwrap().len(), 7);
    }

    #[cfg(unix)]
    #[test]
    fn hard_links_count_once() {
        let root = temp_tree("links");
        fs::hard_link(root.join("b.txt"), root.join("b-link.txt")).unwrap();
        let r = JwalkScanner::default()
            .summarize_directory(&root, 10)
            .unwrap()
            .into_report(root.clone());
        let sizes: Vec<u64> = r
            .children
            .iter()
            .filter(|c| c.path.extension().is_some())
            .map(|c| c.bytes)
            .collect();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.contains(&0) && sizes.iter().any(|&b| b > 0));
    }

    #[test]
    fn cancel_aborts_scan() {
        let root = temp_tree("cancel");
        let scanner = JwalkScanner::default();
        scanner.cancel.store(true, Ordering::Relaxed);
        let res = scanner.summarize_directory(&root, 10);
        fs::remove_dir_all(&root).unwrap();
        assert!(res.is_err());
    }
}
