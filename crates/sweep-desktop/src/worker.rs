use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use sweep_application::use_cases::analyze_disk::AnalyzeDiskUseCase;
use sweep_application::use_cases::clean_junk::CleanJunkUseCase;
use sweep_domain::entities::scan_report::{JunkCandidate, ScanReport};
use sweep_domain::value_objects::byte_size::format_bytes;
use sweep_infrastructure::scanner::JwalkScanner;
use sweep_infrastructure::trash_executor::TrashExecutor;

/// What the background worker is doing; read by the UI every frame.
pub enum Status {
    Idle,
    Scanning,
    Cleaning,
    Ready {
        report: ScanReport,
        notice: Option<String>,
    },
    Failed(String),
}

impl Status {
    pub fn busy(&self) -> bool {
        matches!(self, Status::Scanning | Status::Cleaning)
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
            status: Arc::new(Mutex::new(Status::Idle)),
            scanner: JwalkScanner::default(),
        }
    }

    pub fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn progress(&self) -> u64 {
        self.scanner.progress.load(Ordering::Relaxed)
    }

    pub fn scan(&self, root: PathBuf) {
        self.spawn(Status::Scanning, root, Vec::new());
    }

    /// Trashes `items`, then rescans `root` so the report reflects the freed space.
    pub fn clean(&self, root: PathBuf, items: Vec<JunkCandidate>) {
        self.spawn(Status::Cleaning, root, items);
    }

    fn spawn(&self, start: Status, root: PathBuf, items: Vec<JunkCandidate>) {
        {
            let mut status = self.status();
            if status.busy() {
                return;
            }
            *status = start;
        }
        let status = self.status.clone();
        let scanner = Arc::new(self.scanner.clone());
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => return set(&status, Status::Failed(e.to_string())),
            };
            let result = rt.block_on(async {
                let notice = if items.is_empty() {
                    None
                } else {
                    let out = CleanJunkUseCase::new(Arc::new(TrashExecutor))
                        .execute(&items)
                        .await?;
                    let mut msg = format!(
                        "Moved {} folder(s) to Trash, freed {}.",
                        out.trashed.len(),
                        format_bytes(out.reclaimed_bytes)
                    );
                    if let Some((path, err)) = out.failed.first() {
                        msg += &format!(
                            " {} failed (e.g. {}: {err}).",
                            out.failed.len(),
                            path.display()
                        );
                    }
                    *status.lock().unwrap_or_else(|e| e.into_inner()) = Status::Scanning;
                    Some(msg)
                };
                let report = AnalyzeDiskUseCase::new(scanner).analyze(&root).await?;
                Ok::<_, sweep_application::ports::AppError>(Status::Ready { report, notice })
            });
            set(
                &status,
                result.unwrap_or_else(|e| Status::Failed(e.to_string())),
            );
        });
    }
}

fn set(status: &Mutex<Status>, value: Status) {
    *status.lock().unwrap_or_else(|e| e.into_inner()) = value;
}
