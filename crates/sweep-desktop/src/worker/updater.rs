//! Background version checking, SHA-256 verified downloading, and in-app installer launching.

use super::{Worker, lock};
use std::path::PathBuf;
use sweep_domain::entities::updater::{ReleaseInfo, UpdateStatus};
use sweep_infrastructure::updater::{check_latest_release, download_and_verify, install_update};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn updates_dir() -> PathBuf {
    std::env::temp_dir().join("eay-sweep-updates")
}

impl Worker {
    pub fn update_status(&self) -> UpdateStatus {
        lock(&self.shared).update_status.clone()
    }

    pub fn dismiss_update_banner(&self) {
        let mut s = lock(&self.shared);
        s.update_dismissed = true;
    }

    pub fn update_banner_dismissed(&self) -> bool {
        lock(&self.shared).update_dismissed
    }

    /// Checks GitHub Releases for a newer version in the background.
    /// When `manual` is false (startup auto-check), errors and "up to date" stay quiet.
    pub fn check_for_updates(&self, manual: bool) {
        {
            let mut s = lock(&self.shared);
            if matches!(
                s.update_status,
                UpdateStatus::Checking | UpdateStatus::Downloading(_) | UpdateStatus::Installing(_)
            ) {
                return;
            }
            s.update_status = UpdateStatus::Checking;
            if manual {
                s.update_dismissed = false;
            }
        }
        let shared = self.shared.clone();
        let worker = self.clone();
        std::thread::spawn(move || {
            let res = check_latest_release(APP_VERSION);
            let mut s = lock(&shared);
            match res {
                Ok(Some(info)) => {
                    let ver = info.version.clone();
                    s.update_dismissed = false;
                    s.update_status = UpdateStatus::Available(info);
                    drop(s);
                    worker.notify(
                        "Update available",
                        format!("eay-sweep v{ver} is ready to download."),
                        true,
                    );
                }
                Ok(None) => {
                    s.update_status = UpdateStatus::UpToDate(APP_VERSION.to_string());
                    drop(s);
                    if manual {
                        worker.notify(
                            "Up to date",
                            format!("You're on the latest version (v{APP_VERSION})."),
                            true,
                        );
                    }
                }
                Err(e) => {
                    s.update_status = if manual {
                        UpdateStatus::Error(e.clone())
                    } else {
                        UpdateStatus::Idle
                    };
                    drop(s);
                    if manual {
                        worker.notify("Update check failed", e, false);
                    }
                }
            }
        });
    }

    /// Downloads the release asset and verifies its SHA-256 checksum in the background.
    pub fn download_update(&self, info: ReleaseInfo) {
        {
            let mut s = lock(&self.shared);
            if matches!(
                s.update_status,
                UpdateStatus::Downloading(_) | UpdateStatus::Installing(_)
            ) {
                return;
            }
            s.update_dismissed = false;
            s.update_status = UpdateStatus::Downloading(info.clone());
        }
        let shared = self.shared.clone();
        let worker = self.clone();
        std::thread::spawn(move || {
            let dest = updates_dir();
            match download_and_verify(&info, &dest, APP_VERSION) {
                Ok(path) => {
                    let ver = info.version.clone();
                    lock(&shared).update_status = UpdateStatus::ReadyToInstall { info, path };
                    worker.notify(
                        "Update downloaded",
                        format!("eay-sweep v{ver} verified. Click Install & Restart."),
                        true,
                    );
                }
                Err(e) => {
                    lock(&shared).update_status = UpdateStatus::Error(e.clone());
                    worker.notify("Download failed", e, false);
                }
            }
        });
    }

    /// Launches the downloaded installer and exits cleanly if the updater takes over.
    pub fn apply_update(&self, info: ReleaseInfo, path: PathBuf) {
        lock(&self.shared).update_status = UpdateStatus::Installing(info.version.clone());
        let worker = self.clone();
        let shared = self.shared.clone();
        std::thread::spawn(move || match install_update(&path) {
            Ok(true) => {
                // Give the UI a moment to show "Installing..." then exit so the OS installer swaps files.
                std::thread::sleep(std::time::Duration::from_millis(350));
                std::process::exit(0);
            }
            Ok(false) => {
                lock(&shared).update_status = UpdateStatus::ReadyToInstall { info, path };
                worker.notify(
                    "Update extracted",
                    "Opened update folder. Replace the app binary to finish updating.".into(),
                    true,
                );
            }
            Err(e) => {
                lock(&shared).update_status = UpdateStatus::Error(e.clone());
                worker.notify("Install failed", e, false);
            }
        });
    }
}
