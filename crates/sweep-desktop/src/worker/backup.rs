//! Background cloud/external backup worker: manages targets, runs backups/offloads,
//! tests target connectivity, and performs one-click local restores.

use super::{Worker, lock};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use sweep_domain::entities::backup::{BackupMode, BackupRecord, BackupTarget, BackupTargetConfig};
use sweep_infrastructure::backup::{
    list_rclone_remotes, load_backup_history, load_targets, move_secrets, restore_backup,
    run_backup, save_backup_history, save_targets, target_of, test_target, with_secret,
};
use sweep_infrastructure::secrets;
use uuid::Uuid;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum BackupJobState {
    #[default]
    Idle,
    Running(String),
    Testing(String),
    TestResult(Result<String, String>),
    Done(String),
    Failed(String),
}

impl Worker {
    pub fn init_backup(&self, targets_path: Option<&Path>, history_path: Option<&Path>) {
        let mut targets = load_targets(targets_path);
        if targets_path.is_some() {
            // Earlier versions kept the passwords in this file.
            let before = targets.clone();
            move_secrets(&mut targets, secrets::save);
            if targets != before {
                save_targets(targets_path, &targets);
            }
        }
        let mut s = lock(&self.shared);
        s.backup_targets_path = targets_path.map(Path::to_path_buf);
        s.backup_history_path = history_path.map(Path::to_path_buf);
        s.backup_targets = targets;
        s.backup_history = load_backup_history(history_path);
        s.rclone_remotes = list_rclone_remotes();
    }

    pub fn backup_targets(&self) -> Vec<BackupTargetConfig> {
        lock(&self.shared).backup_targets.clone()
    }

    pub fn backup_history(&self) -> Vec<BackupRecord> {
        lock(&self.shared).backup_history.clone()
    }

    pub fn backup_state(&self) -> BackupJobState {
        lock(&self.shared).backup_state.clone()
    }

    pub fn rclone_remotes(&self) -> Vec<String> {
        lock(&self.shared).rclone_remotes.clone()
    }

    pub fn add_backup_target(&self, name: String, target: BackupTarget) -> Uuid {
        let mut s = lock(&self.shared);
        let id = Uuid::new_v4();
        let mut added = [BackupTargetConfig { id, name, target }];
        let path = s.backup_targets_path.clone();
        if path.is_some() {
            move_secrets(&mut added, secrets::save);
        }
        s.backup_targets.extend(added);
        let copy = s.backup_targets.clone();
        drop(s);
        save_targets(path.as_deref(), &copy);
        id
    }

    pub fn remove_backup_target(&self, id: Uuid) {
        let mut s = lock(&self.shared);
        s.backup_targets.retain(|t| t.id != id);
        let path = s.backup_targets_path.clone();
        let copy = s.backup_targets.clone();
        drop(s);
        if path.is_some() {
            secrets::delete(id);
        }
        save_targets(path.as_deref(), &copy);
    }

    pub fn test_backup_target(&self, cfg: BackupTargetConfig) {
        let label = cfg.target.kind_label().to_string();
        lock(&self.shared).backup_state = BackupJobState::Testing(label);
        self.spawn(move |worker| {
            let res = with_secret(cfg).and_then(|c| test_target(&c.target));
            match &res {
                Ok(msg) => worker.notify("Target ready", msg.clone(), true),
                Err(e) => worker.notify("Target error", e.clone(), false),
            }
            lock(&worker.shared).backup_state = BackupJobState::TestResult(res);
        });
    }

    pub fn start_backup(&self, target_id: Uuid, source: PathBuf, mode: BackupMode, compress: bool) {
        let cfg = {
            let s = lock(&self.shared);
            if matches!(s.backup_state, BackupJobState::Running(_)) {
                return;
            }
            s.backup_targets.iter().find(|t| t.id == target_id).cloned()
        };
        let Some(cfg) = cfg else {
            self.notify(
                "No target selected",
                "Add or pick a backup target first.".into(),
                false,
            );
            return;
        };
        let label = format!(
            "{} -> {}",
            source.file_name().map_or_else(
                || source.display().to_string(),
                |n| n.to_string_lossy().into_owned()
            ),
            cfg.name
        );
        lock(&self.shared).backup_state = BackupJobState::Running(label.clone());
        self.spawn(move |worker| {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    lock(&worker.shared).backup_state = BackupJobState::Failed(e.to_string());
                    return;
                }
            };
            let exclusions = worker.exclusions();
            let backup = with_secret(cfg).and_then(|cfg| {
                rt.block_on(run_backup(&cfg, &source, mode, compress, &exclusions))
            });
            match backup {
                Ok(rec) => {
                    if rec.offloaded {
                        worker.files_removed(&HashSet::from([source.clone()]));
                    }
                    let msg = if rec.offloaded {
                        format!(
                            "Verified & offloaded to {} (local moved to Trash)",
                            rec.target_name
                        )
                    } else {
                        format!("Verified backup saved to {}", rec.target_name)
                    };
                    let mut s = lock(&worker.shared);
                    s.backup_history.insert(0, rec);
                    let hp = s.backup_history_path.clone();
                    let copy = s.backup_history.clone();
                    s.backup_state = BackupJobState::Done(msg.clone());
                    drop(s);
                    save_backup_history(hp.as_deref(), &copy);
                    worker.notify("Backup complete", msg, true);
                }
                Err(e) => {
                    lock(&worker.shared).backup_state = BackupJobState::Failed(e.clone());
                    worker.notify("Backup failed", e, false);
                }
            }
        });
    }

    pub fn restore_backup(&self, record_id: Uuid) {
        let mut s = lock(&self.shared);
        if matches!(s.backup_state, BackupJobState::Running(_)) {
            return;
        }
        let Some(rec) = s.backup_history.iter().find(|r| r.id == record_id).cloned() else {
            return;
        };
        let target = target_of(&rec, &s.backup_targets).cloned();
        s.backup_state = BackupJobState::Running(format!(
            "Restoring {} from {}",
            rec.source_path.display(),
            rec.target_name
        ));
        drop(s);
        self.spawn(move |worker| {
            let restored = target
                .map(with_secret)
                .transpose()
                .and_then(|t| restore_backup(&rec, t.as_ref().map(|t| &t.target)));
            lock(&worker.shared).backup_state = BackupJobState::Idle;
            match restored {
                Ok(path) => worker.notify(
                    "Backup restored",
                    format!("Restored to {}", path.display()),
                    true,
                ),
                Err(e) => worker.notify("Restore failed", e, false),
            }
        });
    }
}
