use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

/// Supported cloud/external backup destination kinds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupTarget {
    /// Local folder, external drive, NAS mount, or desktop-synced cloud folder
    /// (Google Drive for Desktop, iCloud Drive, OneDrive, Dropbox).
    LocalFolder { path: PathBuf },
    /// Any S3-compatible object storage (AWS S3, Cloudflare R2, MinIO, Backblaze B2, Wasabi).
    S3Compatible {
        endpoint: String,
        region: String,
        bucket: String,
        prefix: String,
        access_key: String,
        secret_key: String,
    },
    /// Any WebDAV server (Nextcloud, ownCloud, Koofr, custom NAS).
    WebDav {
        url: String,
        username: String,
        password: String,
    },
    /// Any configured `rclone` remote (unlocks Google Drive, Dropbox, OneDrive, SFTP, etc.).
    Rclone { remote: String, path: String },
}

impl BackupTarget {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::LocalFolder { .. } => "Local / Drive",
            Self::S3Compatible { .. } => "S3-Compatible",
            Self::WebDav { .. } => "WebDAV",
            Self::Rclone { .. } => "rclone",
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::LocalFolder { path } => path.display().to_string(),
            Self::S3Compatible {
                endpoint,
                bucket,
                prefix,
                ..
            } => {
                let p = prefix.trim_matches('/');
                if p.is_empty() {
                    format!("{bucket} @ {endpoint}")
                } else {
                    format!("{bucket}/{p} @ {endpoint}")
                }
            }
            Self::WebDav { url, .. } => url.clone(),
            Self::Rclone { remote, path } => {
                let r = remote.trim_end_matches(':');
                let p = path.trim_start_matches('/');
                if p.is_empty() {
                    format!("{r}:")
                } else {
                    format!("{r}:{p}")
                }
            }
        }
    }

    /// The password or secret key, for targets that have one.
    pub fn secret_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::S3Compatible { secret_key, .. } => Some(secret_key),
            Self::WebDav { password, .. } => Some(password),
            Self::LocalFolder { .. } | Self::Rclone { .. } => None,
        }
    }

    /// True if this target stores plain files on a reachable filesystem path (supports 1-click restore).
    pub fn is_local(&self) -> bool {
        matches!(self, Self::LocalFolder { .. })
    }
}

/// Named backup destination saved in `backup_targets.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupTargetConfig {
    pub id: Uuid,
    pub name: String,
    pub target: BackupTarget,
}

/// Whether to keep the local copy or move it to Trash after verified upload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackupMode {
    #[default]
    Copy,
    Offload,
}

impl BackupMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "Backup (keep local)",
            Self::Offload => "Offload (free space)",
        }
    }
}

/// Completed backup record persisted in `backup_history.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupRecord {
    pub id: Uuid,
    pub target_id: Uuid,
    pub target_name: String,
    pub target_kind: String,
    pub source_path: PathBuf,
    pub remote_location: String,
    pub bytes: u64,
    pub blake3: String,
    pub compressed: bool,
    pub offloaded: bool,
    pub created_unix: i64,
    /// The backup is a path on this computer. Otherwise its target is needed to restore it.
    pub can_restore_local: bool,
}

impl BackupRecord {
    pub fn short_hash(&self) -> &str {
        if self.blake3.len() >= 12 {
            &self.blake3[..12]
        } else {
            &self.blake3
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_all_target_variants() {
        let targets = vec![
            BackupTarget::LocalFolder {
                path: PathBuf::from("/Volumes/Backup"),
            },
            BackupTarget::S3Compatible {
                endpoint: "https://s3.example.com".into(),
                region: "auto".into(),
                bucket: "sweeps".into(),
                prefix: "mac".into(),
                access_key: "AK".into(),
                secret_key: "SK".into(),
            },
            BackupTarget::WebDav {
                url: "https://cloud.example.com/dav".into(),
                username: "user".into(),
                password: "pw".into(),
            },
            BackupTarget::Rclone {
                remote: "gdrive".into(),
                path: "Backups/sweep".into(),
            },
        ];
        for t in targets {
            assert!(!t.summary().is_empty());
            assert!(!t.kind_label().is_empty());
        }
    }
}
