use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;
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
        report: ScanReport,
        notice: Option<Notice>,
    },
    Failed(String),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Status::Scanning(_) | Status::Cleaning(_))
    }
}

/// Runs scans/cleans on a background thread so the UI thread never blocks.
pub struct Worker {
    status: Arc<Mutex<Status>>,
    scanner: JwalkScanner,
}

impl Worker {
    pub fn new() -> Self {
        Self {
            status: Arc::new(Mutex::new(Status::Idle { cancelled: false })),
            scanner: JwalkScanner::default(),
        }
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
                let report = AnalyzeDiskUseCase::new(Arc::new(scanner.clone()))
                    .analyze(&root)
                    .await?;
                Ok::<_, AppError>(Status::Ready { report, notice })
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

fn lock(status: &Mutex<Status>) -> MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(|e| e.into_inner())
}
