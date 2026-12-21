use std::path::PathBuf;
use sweep_application::ports::{AppError, HistoryRepoPort};
use sweep_domain::entities::history::CleanupRecord;

/// Keeps at most this many cleanups; older ones are dropped on save.
const MAX_RECORDS: usize = 200;

/// Cleanup history as one JSON file.
/// shortcut: whole-file rewrite per save, fine for MAX_RECORDS; move to a database if records grow far past it.
pub struct JsonHistoryRepo {
    path: PathBuf,
}

impl JsonHistoryRepo {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
}

impl HistoryRepoPort for JsonHistoryRepo {
    fn load(&self) -> Result<Vec<CleanupRecord>, AppError> {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| AppError::Storage(format!("{}: {e}", self.path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(AppError::Storage(e.to_string())),
        }
    }

    fn save(&self, records: &[CleanupRecord]) -> Result<(), AppError> {
        let records = &records[records.len().saturating_sub(MAX_RECORDS)..];
        let err = |e: &dyn std::fmt::Display| AppError::Storage(e.to_string());
        let json = serde_json::to_vec_pretty(records).map_err(|e| err(&e))?;
        crate::fs_util::write_atomic(&self.path, &json).map_err(|e| err(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::entities::history::{HistoryItemKind, TrashedItem};

    #[test]
    fn round_trips_and_caps_records() {
        let dir = std::env::temp_dir().join(format!("sweep-history-{}", std::process::id()));
        let repo = JsonHistoryRepo::new(dir.join("history.json"));
        assert!(repo.load().unwrap().is_empty());
        let rec = |i: u64| {
            CleanupRecord::new(
                PathBuf::from("/u"),
                "file",
                vec![TrashedItem {
                    original: PathBuf::from("/u/a"),
                    in_trash: None,
                    bytes: i,
                    restored: false,
                    kind: HistoryItemKind::Trash,
                }],
            )
        };
        let all: Vec<CleanupRecord> = (0..MAX_RECORDS as u64 + 5).map(rec).collect();
        repo.save(&all).unwrap();
        let back = repo.load().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back.len(), MAX_RECORDS);
        assert_eq!(back.last(), all.last());
    }
}
