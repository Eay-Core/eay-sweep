use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime};
use sweep_application::ports::AppError;
use sweep_application::use_cases::analyze_disk::AnalyzeDiskUseCase;
use sweep_application::use_cases::clean_junk::CleanJunkUseCase;
use sweep_domain::entities::scan_report::{JunkCandidate, ScanReport};
use sweep_domain::value_objects::byte_size::format_bytes;
use sweep_infrastructure::scanner::JwalkScanner;
use sweep_infrastructure::trash_executor::TrashExecutor;

/// Result message of a clean, shown as a toast. `ok` is false when some items failed.
pub struct Notice {
    pub text: String,
    pub ok: bool,
}

/// What the background worker is doing; read by the UI every frame.
pub enum Status {
    Idle {
        cancelled: bool,
    },
    Scanning(Instant),
    Cleaning(Instant),
    Ready {
        report: Arc<ScanReport>,
        scanned_at: SystemTime,
        notice: Option<Notice>,
    },
    Failed(String),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Status::Scanning(_) | Status::Cleaning(_))
    }
}

/// Finished scans by root, so revisiting a folder is instant.
type Cache = HashMap<PathBuf, (Arc<ScanReport>, SystemTime)>;

/// Runs scans/cleans on a background thread so the UI thread never blocks.
pub struct Worker {
    status: Arc<Mutex<Status>>,
    scanner: JwalkScanner,
    cache: Arc<Mutex<Cache>>,
}

impl Worker {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(Status::Idle { cancelled: false })),
            scanner: JwalkScanner::default(),
            cache: Arc::default(),
        }
    }

    /// Shows the cached report for `root` if there is one; returns false when a scan is needed.
    pub fn open_cached(&self, root: &Path) -> bool {
        let Some((report, scanned_at)) = lock(&self.cache).get(root).cloned() else {
            return false;
        };
        let mut status = self.status();
        if status.busy() {
            return true;
        }
        *status = Status::Ready {
            report,
            scanned_at,
            notice: None,
        };
        true
    }

    pub fn status(&self) -> MutexGuard<'_, Status> {
        lock(&self.status)
    }

    pub fn progress(&self) -> u64 {
        self.scanner.progress.load(Ordering::Relaxed)
    }

    pub fn scan(&self, root: PathBuf) {
        self.spawn(Status::Scanning(Instant::now()), root, Vec::new());
    }

    /// Stops a running scan; the status falls back to `Idle { cancelled: true }`.
    pub fn cancel(&self) {
        self.scanner.cancel.store(true, Ordering::Relaxed);
    }

    /// Trashes `items`, then rescans `root` so the report reflects the freed space.
    pub fn clean(&self, root: PathBuf, items: Vec<JunkCandidate>) {
        // Sizes change for the cleaned folder, everything above it and everything inside it.
        lock(&self.cache).retain(|k, _| !(k.starts_with(&root) || root.starts_with(k)));
        self.spawn(Status::Cleaning(Instant::now()), root, items);
    }

    fn spawn(&self, start: Status, root: PathBuf, items: Vec<JunkCandidate>) {
        {
            let mut status = self.status();
            if status.busy() {
                return;
            }
            *status = start;
        }
        self.scanner.cancel.store(false, Ordering::Relaxed);
        let status = self.status.clone();
        let cache = self.cache.clone();
        let scanner = self.scanner.clone();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => return *lock(&status) = Status::Failed(e.to_string()),
            };
            let result = rt.block_on(async {
                let notice = if items.is_empty() {
                    None
                } else {
                    let out = CleanJunkUseCase::new(Arc::new(TrashExecutor))
                        .execute(&items)
                        .await?;
                    let mut text = format!(
                        "Moved {} folder(s) to Trash, freed {}.",
                        out.trashed.len(),
                        format_bytes(out.reclaimed_bytes)
                    );
                    if let Some((path, err)) = out.failed.first() {
                        text += &format!(
                            " {} failed (e.g. {}: {err}).",
                            out.failed.len(),
                            path.display()
                        );
                    }
                    *lock(&status) = Status::Scanning(Instant::now());
                    Some(Notice {
                        text,
                        ok: out.failed.is_empty(),
                    })
                };
                let report = Arc::new(
                    AnalyzeDiskUseCase::new(Arc::new(scanner.clone()))
                        .analyze(&root)
                        .await?,
                );
                let scanned_at = SystemTime::now();
                lock(&cache).insert(root.clone(), (report.clone(), scanned_at));
                Ok::<_, AppError>(Status::Ready {
                    report,
                    scanned_at,
                    notice,
                })
            });
            *lock(&status) = match result {
                Ok(s) => s,
                Err(_) if scanner.cancel.load(Ordering::Relaxed) => {
                    Status::Idle { cancelled: true }
                }
                Err(e) => Status::Failed(e.to_string()),
            };
        });
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
