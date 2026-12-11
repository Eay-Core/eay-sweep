use async_trait::async_trait;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;
use sweep_application::ports::{AppError, FileScannerPort, ScannedFile};

/// Parallel directory walker (jwalk). Symlinks are not followed; unreadable entries are skipped.
#[derive(Default, Clone)]
pub struct JwalkScanner {
    /// Entries visited so far in the current scan, for live progress in the UI.
    pub progress: Arc<AtomicU64>,
}

#[async_trait]
impl FileScannerPort for JwalkScanner {
    async fn scan_directory(&self, root: &Path) -> Result<Vec<ScannedFile>, AppError> {
        if !root.is_dir() {
            return Err(AppError::Io(format!(
                "{} is not a directory",
                root.display()
            )));
        }
        let root: PathBuf = root.to_path_buf();
        let progress = self.progress.clone();
        progress.store(0, Ordering::Relaxed);
        tokio::task::spawn_blocking(move || walk(&root, &progress))
            .await
            .map_err(|e| AppError::Io(e.to_string()))
    }
}

fn walk(root: &Path, progress: &AtomicU64) -> Vec<ScannedFile> {
    jwalk::WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.depth > 0)
        .filter_map(|e| {
            progress.fetch_add(1, Ordering::Relaxed);
            let meta = e.metadata().ok()?;
            let is_dir = meta.is_dir();
            Some(ScannedFile {
                path: e.path(),
                size: if is_dir { 0 } else { meta.len() },
                modified_unix: meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64),
                is_dir,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[tokio::test]
    async fn scans_files_and_dirs_below_root() {
        let root = std::env::temp_dir().join(format!("sweep-scan-{}", std::process::id()));
        fs::create_dir_all(root.join("a/node_modules")).unwrap();
        fs::write(root.join("a/node_modules/x.js"), [0u8; 10]).unwrap();
        fs::write(root.join("b.txt"), [0u8; 3]).unwrap();

        let scanner = JwalkScanner::default();
        let files = scanner.scan_directory(&root).await.unwrap();
        fs::remove_dir_all(&root).unwrap();

        let total: u64 = files.iter().map(|f| f.size).sum();
        assert_eq!(total, 13);
        assert_eq!(files.iter().filter(|f| f.is_dir).count(), 2);
        assert!(files.iter().all(|f| f.path != root));
        assert_eq!(scanner.progress.load(Ordering::Relaxed), 4);
    }
}
