use async_trait::async_trait;
use rayon::prelude::*;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;
use sweep_application::ports::{AppError, FileScannerPort, ScannedFile};
use sweep_application::use_cases::analyze_disk::DirSummary;

/// Parallel directory scanner. Symlinks are not followed; unreadable entries are skipped.
#[derive(Default, Clone)]
pub struct JwalkScanner {
    /// Entries visited so far in the current scan, for live progress in the UI.
    pub progress: Arc<AtomicU64>,
}

#[async_trait]
impl FileScannerPort for JwalkScanner {
    async fn scan_directory(&self, root: &Path) -> Result<Vec<ScannedFile>, AppError> {
        ensure_dir(root)?;
        let root = root.to_path_buf();
        tokio::task::spawn_blocking(move || {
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
                        size: if meta.is_dir() { 0 } else { meta.len() },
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
        Ok(summarize(
            root,
            DirSummary::root(top_files),
            top_files,
            &self.progress,
        ))
    }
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

/// Reads `dir`, adds its files, then folds its subdirectories in parallel (rayon work
/// stealing). Only per-directory summaries are alive at any time, never the file list.
fn summarize(dir: &Path, mut sum: DirSummary, top: usize, progress: &AtomicU64) -> DirSummary {
    let Ok(read) = fs::read_dir(dir) else {
        return sum;
    };
    let mut subdirs = Vec::new();
    let mut has_cargo = false;
    for entry in read.flatten() {
        progress.fetch_add(1, Ordering::Relaxed);
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            subdirs.push(entry.path());
            continue;
        }
        has_cargo |= entry.file_name() == "Cargo.toml";
        // DirEntry::metadata does not follow symlinks, so a link counts as its own size.
        let size = entry.metadata().map_or(0, |m| m.len());
        sum.add_file(size, || entry.path());
    }
    let kids = subdirs
        .into_par_iter()
        .fold(
            || sum.sibling(),
            |mut acc, path| {
                let child = summarize(&path, DirSummary::new(top), top, progress);
                acc.add_dir(path, child, has_cargo);
                acc
            },
        )
        .reduce(|| sum.sibling(), DirSummary::merge);
    sum.merge(kids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_tree_with_junk() {
        let root = std::env::temp_dir().join(format!("sweep-scan-{}", std::process::id()));
        fs::create_dir_all(root.join("a/node_modules/x/node_modules")).unwrap();
        fs::write(root.join("a/node_modules/x/index.js"), [0u8; 10]).unwrap();
        fs::write(root.join("a/node_modules/x/node_modules/y.js"), [0u8; 4]).unwrap();
        fs::write(root.join("b.txt"), [0u8; 3]).unwrap();

        let scanner = JwalkScanner::default();
        let r = scanner
            .summarize_directory(&root, 10)
            .unwrap()
            .into_report(root.clone());
        let flat = futures_lite(scanner.scan_directory(&root));
        fs::remove_dir_all(&root).unwrap();

        assert_eq!((r.total_bytes, r.file_count, r.dir_count), (17, 3, 4));
        assert_eq!(r.children.len(), 2);
        assert_eq!(r.junk.len(), 1);
        assert_eq!(r.junk[0].bytes, 14);
        assert_eq!(scanner.progress.load(Ordering::Relaxed), 7);
        assert_eq!(flat.unwrap().len(), 7);
    }

    fn futures_lite<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }
}
