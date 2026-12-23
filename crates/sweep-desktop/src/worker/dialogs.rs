//! Folder and save dialogs. They open here but are waited for on a thread, so the window keeps
//! working while one is open.

use super::{Worker, lock, run};
use rfd::AsyncFileDialog;
use std::path::{Path, PathBuf};
use sweep_infrastructure::fs_util::write_atomic;

/// What a picked folder is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderPurpose {
    /// Show it as the current folder.
    Open,
    /// Destination of a new local backup target.
    BackupTarget,
    /// Add it to the exclusion list.
    Exclude,
}

#[derive(Default)]
pub(super) struct DialogShared {
    open: bool,
    picked: Vec<(FolderPurpose, PathBuf)>,
}

impl Worker {
    /// Asks for a folder. The answer arrives through [`Self::take_picked`]. Call on the main
    /// thread: macOS allows opening a dialog only there.
    pub fn pick_folder(&self, purpose: FolderPurpose, start: &Path) {
        if !self.claim_dialog() {
            return;
        }
        let dialog = AsyncFileDialog::new().set_directory(start).pick_folder();
        let worker = self.clone();
        // Not `spawn`: waiting for the user is not a running job.
        std::thread::spawn(move || {
            let picked = run(dialog).ok().flatten();
            {
                let mut s = lock(&worker.shared);
                s.dialogs.open = false;
                if let Some(folder) = picked {
                    s.dialogs
                        .picked
                        .push((purpose, folder.path().to_path_buf()));
                }
            }
            worker.wake.now();
        });
    }

    /// Folders picked since the last call.
    pub fn take_picked(&self) -> Vec<(FolderPurpose, PathBuf)> {
        std::mem::take(&mut lock(&self.shared).dialogs.picked)
    }

    /// Asks where to save `csv` and writes it there. Call on the main thread.
    pub fn export_csv(&self, name: &str, csv: String) {
        if !self.claim_dialog() {
            return;
        }
        let dialog = AsyncFileDialog::new()
            .set_file_name(name)
            .add_filter("CSV", &["csv"])
            .save_file();
        let worker = self.clone();
        std::thread::spawn(move || {
            let target = run(dialog).ok().flatten();
            lock(&worker.shared).dialogs.open = false;
            if let Some(file) = target {
                match write_atomic(file.path(), csv.as_bytes()) {
                    Ok(()) => worker.notify(
                        "List exported",
                        format!("Saved to {}", file.path().display()),
                        true,
                    ),
                    Err(e) => worker.notify("Export failed", e.to_string(), false),
                }
            }
        });
    }

    /// One dialog at a time. False when one is open already.
    fn claim_dialog(&self) -> bool {
        !std::mem::replace(&mut lock(&self.shared).dialogs.open, true)
    }
}
