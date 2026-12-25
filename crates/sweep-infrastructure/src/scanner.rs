use crate::exclusions::ensure_scannable;
use async_trait::async_trait;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;
use sweep_application::ports::{AppError, FileScannerPort, ScannedFile};
use sweep_application::use_cases::analyze_disk::DirSummary;
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::junk::{Markers, classify_dir};
use sweep_domain::value_objects::exclusions::Exclusions;

/// Folders with at least this many entries get a report of their own in
/// [`JwalkScanner::subfolders`]. Reading a smaller one again takes a moment.
pub const SUBFOLDER_MIN_ENTRIES: u64 = 3000;

/// Folders with the bytes found in each so far.
pub type FolderSizes = Vec<(PathBuf, Arc<AtomicU64>)>;

/// Parallel directory scanner. Symlinks are not followed; unreadable entries are skipped.
/// Sizes are what files occupy on disk (sparse files count their allocated blocks, hard
/// links count once), so totals match what cleaning can actually free.
#[derive(Default, Clone)]
pub struct JwalkScanner {
    /// Entries visited so far in the current scan, for live progress in the UI.
    pub progress: Arc<AtomicU64>,
    /// Bytes found so far in each folder directly inside the one that is summarized, in the order
    /// they were started. The files next to them are under the path of that folder itself.
    pub sizes: Arc<Mutex<FolderSizes>>,
    /// Set to abort a running [`FileScannerPort::summarize_directory`]; the caller resets it.
    pub cancel: Arc<AtomicBool>,
    /// Folders that are never entered.
    pub exclusions: Arc<Exclusions>,
    /// When set, collects a report of every big folder inside the summarized one, so opening
    /// it later needs no scan.
    pub subfolders: Option<Arc<Mutex<Vec<ScanReport>>>>,
}

impl JwalkScanner {
    pub fn new(exclusions: Arc<Exclusions>) -> Self {
        Self {
            exclusions,
            ..Self::default()
        }
    }
}

#[async_trait]
impl FileScannerPort for JwalkScanner {
    async fn scan_directory(&self, root: &Path) -> Result<Vec<ScannedFile>, AppError> {
        ensure_dir(root)?;
        ensure_scannable(&self.exclusions, root)?;
        let root = root.to_path_buf();
        let exclusions = self.exclusions.clone();
        tokio::task::spawn_blocking(move || {
            let seen = Mutex::new(HashSet::new());
            jwalk::WalkDir::new(&root)
                .skip_hidden(false)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
                .filter(|e| e.depth > 0 && !exclusions.contains(&e.path()))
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
        ensure_scannable(&self.exclusions, root)?;
        self.progress.store(0, Ordering::Relaxed);
        let ctx = Ctx {
            top: top_files,
            subfolders: self.subfolders.as_deref(),
            sizes: &self.sizes,
            progress: &self.progress,
            cancel: &self.cancel,
            exclusions: &self.exclusions,
            seen_links: Mutex::new(HashSet::new()),
        };
        ctx.sizes.lock().unwrap_or_else(|e| e.into_inner()).clear();
        let sum = summarize(root, DirSummary::root(top_files), None, &ctx);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(AppError::Io("scan cancelled".into()));
        }
        Ok(sum)
    }

    fn list_files(&self, root: &Path, min_size: u64) -> Result<Vec<ScannedFile>, AppError> {
        ensure_dir(root)?;
        ensure_scannable(&self.exclusions, root)?;
        self.progress.store(0, Ordering::Relaxed);
        let ctx = Ctx {
            top: 0,
            subfolders: None,
            sizes: &self.sizes,
            progress: &self.progress,
            cancel: &self.cancel,
            exclusions: &self.exclusions,
            seen_links: Mutex::new(HashSet::new()),
        };
        let files = list(root, min_size, &ctx);
        if self.cancel.load(Ordering::Relaxed) {
            return Err(AppError::Io("scan cancelled".into()));
        }
        Ok(files)
    }
}

/// Virtual/system mount trees that stall or double-count real data when scanning `/`.
pub(crate) fn is_virtual_mount(path: &Path) -> bool {
    matches!(
        path.to_str(),
        Some("/dev" | "/proc" | "/sys" | "/System/Volumes" | "/Volumes")
    )
}

/// Files of at least `min` bytes under `dir`, subdirectories in parallel. `.git` and
/// dependency/build folders recognizable by name are skipped: their copies are expected.
fn list(dir: &Path, min: u64, ctx: &Ctx) -> Vec<ScannedFile> {
    if ctx.cancel.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    for entry in read.flatten() {
        ctx.progress.fetch_add(1, Ordering::Relaxed);
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            let skip = is_virtual_mount(&path)
                || ctx.exclusions.contains(&path)
                || entry.file_name() == ".git"
                || classify_dir(&path, Markers::default(), Markers::default()).is_some();
            if !skip {
                subdirs.push(path);
            }
            continue;
        }
        if !kind.is_file() {
            continue; // symlinks, sockets, ...
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        // A repeat hard link is the same data, not a duplicate.
        if meta.len() < min || !first_link(&meta, &ctx.seen_links) {
            continue;
        }
        files.push(ScannedFile {
            path,
            size: meta.len(),
            modified_unix: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs() as i64),
            is_dir: false,
        });
    }
    files.par_extend(
        subdirs
            .into_par_iter()
            .flat_map_iter(|d| list(&d, min, ctx)),
    );
    files
}

impl Ctx<'_> {
    fn size_of(&self, folder: &Path) -> Arc<AtomicU64> {
        let size = Arc::new(AtomicU64::new(0));
        let mut sizes = self.sizes.lock().unwrap_or_else(|e| e.into_inner());
        sizes.push((folder.to_path_buf(), size.clone()));
        size
    }
}

struct Ctx<'a> {
    top: usize,
    subfolders: Option<&'a Mutex<Vec<ScanReport>>>,
    sizes: &'a Mutex<FolderSizes>,
    progress: &'a AtomicU64,
    cancel: &'a AtomicBool,
    exclusions: &'a Exclusions,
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
pub(crate) fn disk_size(meta: &fs::Metadata, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    use std::os::unix::fs::MetadataExt;
    if first_link(meta, seen) {
        meta.blocks() * 512
    } else {
        0
    }
}

#[cfg(not(unix))]
pub(crate) fn disk_size(meta: &fs::Metadata, _seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    meta.len()
}

/// False for the second and later sightings of a hard-linked inode.
#[cfg(unix)]
fn first_link(meta: &fs::Metadata, seen: &Mutex<HashSet<(u64, u64)>>) -> bool {
    use std::os::unix::fs::MetadataExt;
    meta.nlink() <= 1
        || seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn first_link(_meta: &fs::Metadata, _seen: &Mutex<HashSet<(u64, u64)>>) -> bool {
    true
}

/// Reads `dir`, adds its files (all before any subdirectory, as [`DirSummary`] requires),
/// then folds its subdirectories in parallel (rayon work
/// stealing). Only per-directory summaries are alive at any time, never the file list.
/// `size` counts for the folder at the top that `dir` is in; `None` when `dir` is above those.
fn summarize(dir: &Path, mut sum: DirSummary, size: Option<&AtomicU64>, ctx: &Ctx) -> DirSummary {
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
            let path = entry.path();
            if !is_virtual_mount(&path) && !ctx.exclusions.contains(&path) {
                subdirs.push(path);
            }
            continue;
        }
        // DirEntry::metadata does not follow symlinks, so a link counts as itself.
        let size = entry
            .metadata()
            .map_or(0, |m| disk_size(&m, &ctx.seen_links));
        let name = entry.file_name();
        sum.add_file(&name.to_string_lossy(), size, || entry.path());
    }
    match size {
        Some(size) => _ = size.fetch_add(sum.bytes, Ordering::Relaxed),
        None => ctx.size_of(dir).store(sum.bytes, Ordering::Relaxed),
    }
    let kids = subdirs
        .into_par_iter()
        .fold(
            || sum.sibling(),
            |mut acc, path| {
                let own = size.is_none().then(|| ctx.size_of(&path));
                let size = size.or(own.as_deref());
                let child = match ctx.subfolders {
                    None => summarize(&path, DirSummary::new(ctx.top), size, ctx),
                    Some(kept) => {
                        let child = summarize(&path, DirSummary::root(ctx.top), size, ctx);
                        if child.files + child.dirs >= SUBFOLDER_MIN_ENTRIES {
                            let report = child.clone().into_report(path.clone());
                            kept.lock().unwrap_or_else(|e| e.into_inner()).push(report);
                        }
                        child
                    }
                };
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
        // `a` with all that is in it, and `b.txt` under the root.
        let sizes = scanner.sizes.lock().unwrap();
        let size = |p: &Path| {
            let (_, size) = sizes.iter().find(|(q, _)| q == p).unwrap();
            size.load(Ordering::Relaxed)
        };
        assert_eq!(sizes.len(), 2);
        assert_eq!(size(&root) + size(&root.join("a")), r.total_bytes);
        assert!(size(&root) > 0 && size(&root.join("a")) > size(&root));
        assert_eq!(flat.unwrap().len(), 7);
    }

    #[test]
    fn excluded_folders_are_not_entered() {
        let root = temp_tree("excluded");
        let skip = root.join("a").join("node_modules");
        let scanner = JwalkScanner::new(Arc::new(Exclusions::new([skip.clone()])));
        let r = scanner
            .summarize_directory(&root, 10)
            .unwrap()
            .into_report(root.clone());
        let listed = scanner.list_files(&root, 0).unwrap();
        let itself = scanner.summarize_directory(&skip, 10);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!((r.file_count, r.dir_count, r.junk.len()), (1, 1, 0));
        assert_eq!(listed.len(), 1);
        assert!(itself.is_err());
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

    #[cfg(unix)]
    #[test]
    fn list_files_skips_junk_small_files_and_hard_links() {
        let root = temp_tree("list");
        fs::write(root.join("big.bin"), [1u8; 100]).unwrap();
        fs::hard_link(root.join("big.bin"), root.join("big-link.bin")).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/big.bin"), [1u8; 100]).unwrap();
        let mut files: Vec<String> = JwalkScanner::default()
            .list_files(&root, 50)
            .unwrap()
            .into_iter()
            .map(|f| f.path.strip_prefix(&root).unwrap().display().to_string())
            .collect();
        fs::remove_dir_all(&root).unwrap();
        files.sort();
        // One of big.bin / big-link.bin (whichever was seen first) plus docs/big.bin.
        assert_eq!(files.len(), 2);
        assert!(files.contains(&"docs/big.bin".to_string()));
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
