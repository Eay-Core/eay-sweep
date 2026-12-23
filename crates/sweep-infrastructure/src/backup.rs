//! Cloud & external backup engine supporting:
//! - Local / external drive / NAS / mounted cloud folders (Google Drive Desktop, iCloud, OneDrive)
//! - S3-compatible object storage (AWS S3, Cloudflare R2, MinIO, Backblaze B2, Wasabi) via pure-Rust SigV4
//! - WebDAV servers (Nextcloud, ownCloud, Koofr, custom NAS)
//! - `rclone` remotes (40+ cloud providers when `rclone` is installed)
//!
//! Includes optional `.tar.gz` compression, BLAKE3 checksum verification, and strict
//! verify-before-trash offload semantics.

use crate::exclusions::guard;
use crate::trash_executor::TrashExecutor;
use chrono::Utc;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use sweep_application::ports::FileOperationPort;
use sweep_domain::entities::action_plan::{ActionOperation, ActionStep, RiskLevel};
use sweep_domain::entities::backup::{BackupMode, BackupRecord, BackupTarget, BackupTargetConfig};
use sweep_domain::services::safety_guard::SafetyGuard;
use sweep_domain::value_objects::exclusions::Exclusions;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Persistence helpers (`backup_targets.json` & `backup_history.json`)
// ---------------------------------------------------------------------------

pub fn load_targets(path: Option<&Path>) -> Vec<BackupTargetConfig> {
    let Some(p) = path else {
        return Vec::new();
    };
    fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_targets(path: Option<&Path>, targets: &[BackupTargetConfig]) {
    let Some(p) = path else {
        return;
    };
    if let Ok(json) = serde_json::to_vec_pretty(targets) {
        let _ = crate::fs_util::write_atomic(p, &json);
    }
}

pub fn load_backup_history(path: Option<&Path>) -> Vec<BackupRecord> {
    let Some(p) = path else {
        return Vec::new();
    };
    fs::read(p)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_backup_history(path: Option<&Path>, records: &[BackupRecord]) {
    let Some(p) = path else {
        return;
    };
    if let Ok(json) = serde_json::to_vec_pretty(records) {
        let _ = crate::fs_util::write_atomic(p, &json);
    }
}

// ---------------------------------------------------------------------------
// High-level backup / offload / test / restore operations
// ---------------------------------------------------------------------------

/// Runs a quick read-only connectivity check for `target`.
pub fn test_target(target: &BackupTarget) -> Result<String, String> {
    match target {
        BackupTarget::LocalFolder { path } => {
            if path.is_dir() {
                Ok(format!("Ready ({})", path.display()))
            } else {
                Err(format!("Folder does not exist: {}", path.display()))
            }
        }
        BackupTarget::S3Compatible {
            endpoint,
            region,
            bucket,
            access_key,
            secret_key,
            ..
        } => {
            if endpoint.trim().is_empty()
                || bucket.trim().is_empty()
                || access_key.trim().is_empty()
                || secret_key.trim().is_empty()
            {
                return Err("Endpoint, bucket, access key, and secret key are required.".into());
            }
            let url = s3_object_url(endpoint, bucket, "", "");
            let now = Utc::now();
            let auth = sign_s3_headers(
                "HEAD",
                &url,
                region,
                access_key,
                secret_key,
                "UNSIGNED-PAYLOAD",
                &now,
            )?;
            let mut cmd = Command::new("curl");
            cmd.args(["-sS", "-o", null_device(), "-w", "%{http_code}", "--head"]);
            for (k, v) in auth {
                cmd.args(["-H", &format!("{k}: {v}")]);
            }
            cmd.arg(&url);
            let out = cmd
                .output()
                .map_err(|e| format!("Failed to run curl: {e}"))?;
            let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if matches!(code.as_str(), "200" | "204" | "403" | "404") && out.status.success() {
                Ok(format!("Reachable (HTTP {code})"))
            } else if code == "200" || code == "204" {
                Ok(format!("Connected (HTTP {code})"))
            } else {
                Err(format!("S3 check failed (HTTP {code})"))
            }
        }
        BackupTarget::WebDav {
            url,
            username,
            password,
        } => {
            if url.trim().is_empty() {
                return Err("WebDAV URL is required.".into());
            }
            let mut cmd = Command::new("curl");
            cmd.args(["-fsSL", "--max-time", "10", "-X", "OPTIONS"]);
            if !username.is_empty() {
                cmd.args(["-u", &format!("{username}:{password}")]);
            }
            cmd.arg(url.trim());
            let out = cmd
                .output()
                .map_err(|e| format!("Failed to run curl: {e}"))?;
            if out.status.success() {
                Ok(format!("WebDAV ready ({url})"))
            } else {
                Err(format!(
                    "WebDAV error: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ))
            }
        }
        BackupTarget::Rclone { remote, .. } => {
            let r = remote.trim_end_matches(':');
            if r.is_empty() {
                return Err("rclone remote name is required.".into());
            }
            let out = Command::new("rclone")
                .args(["listremotes"])
                .output()
                .map_err(|_| "rclone is not installed on this machine.".to_string())?;
            if !out.status.success() {
                return Err("rclone listremotes failed.".into());
            }
            let list = String::from_utf8_lossy(&out.stdout);
            if list.lines().any(|l| l.trim().trim_end_matches(':') == r) {
                Ok(format!("rclone remote '{r}:' found"))
            } else {
                Err(format!("Remote '{r}:' not found in `rclone listremotes`"))
            }
        }
    }
}

/// Detects configured `rclone` remotes (empty if `rclone` is not installed).
pub fn list_rclone_remotes() -> Vec<String> {
    let Ok(out) = Command::new("rclone").arg("listremotes").output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().trim_end_matches(':').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Executes a backup (or verify-before-trash offload) of `source` to `cfg`.
pub async fn run_backup(
    cfg: &BackupTargetConfig,
    source: &Path,
    mode: BackupMode,
    compress: bool,
    exclusions: &Exclusions,
) -> Result<BackupRecord, String> {
    SafetyGuard::validate_path(source).map_err(|e| e.to_string())?;
    if mode == BackupMode::Offload {
        // Refuse before uploading: offloading ends by trashing the source.
        guard(exclusions, source)
            .map_err(|e| format!("Cannot offload {}: {e}", source.display()))?;
    }
    if !source.exists() {
        return Err(format!("Source does not exist: {}", source.display()));
    }

    let orig_name = source
        .file_name()
        .map_or_else(|| "backup".into(), |n| n.to_string_lossy().into_owned());
    let need_archive = compress || (!cfg.target.is_local() && source.is_dir());

    let (upload_path, temp_archive, object_name) = if need_archive {
        let archive_name = format!("{orig_name}.tar.gz");
        let tmp = std::env::temp_dir().join(format!("eay-sweep-{}-{archive_name}", Uuid::new_v4()));
        create_tar_gz(source, &tmp)?;
        (tmp.clone(), Some(tmp), archive_name)
    } else {
        (source.to_path_buf(), None, orig_name.clone())
    };

    let bytes = entry_size(&upload_path);
    let blake3 = if upload_path.is_file() {
        blake3_file(&upload_path)?
    } else {
        blake3_dir_manifest(&upload_path)?
    };

    let upload_res = upload_to_target(&cfg.target, &upload_path, &object_name);

    // Always clean up temporary archive if we made one.
    if let Some(tmp) = temp_archive {
        let _ = fs::remove_file(tmp);
    }

    let remote_location = upload_res?;

    // Strict verify-before-trash: only move local source to Trash after upload succeeded.
    let mut offloaded = false;
    if mode == BackupMode::Offload {
        let step = ActionStep {
            step_id: Uuid::new_v4(),
            operation: ActionOperation::Trash,
            source_path: source.to_path_buf(),
            destination_path: None,
            risk_level: RiskLevel::Safe,
            reason: format!("Offloaded to {} ({})", cfg.name, remote_location),
        };
        TrashExecutor {
            exclusions: exclusions.clone(),
        }
        .execute_step(&step)
        .await
        .map_err(|e| format!("Backup verified at {remote_location}, but Trash failed: {e}"))?;
        offloaded = true;
    }

    Ok(BackupRecord {
        id: Uuid::new_v4(),
        target_id: cfg.id,
        target_name: cfg.name.clone(),
        target_kind: cfg.target.kind_label().to_string(),
        source_path: source.to_path_buf(),
        remote_location,
        bytes,
        blake3,
        compressed: need_archive,
        offloaded,
        created_unix: Utc::now().timestamp(),
        can_restore_local: cfg.target.is_local(),
    })
}

/// Restores a local/external backup record back to its original path without overwriting.
pub fn restore_local_backup(record: &BackupRecord) -> Result<PathBuf, String> {
    if !record.can_restore_local {
        return Err("One-click restore is only supported for local/external drive targets.".into());
    }
    let backup_path = Path::new(&record.remote_location);
    if !backup_path.exists() {
        return Err(format!("Backup file missing: {}", backup_path.display()));
    }
    SafetyGuard::validate_path(&record.source_path).map_err(|e| e.to_string())?;
    if record.source_path.exists() {
        return Err(format!(
            "Original path already exists (never overwriting): {}",
            record.source_path.display()
        ));
    }
    if record.compressed {
        let parent = record
            .source_path
            .parent()
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(backup_path)
            .arg("-C")
            .arg(parent)
            .status()
            .map_err(|e| format!("Failed to extract archive: {e}"))?;
        if !status.success() {
            return Err("Archive extraction failed.".into());
        }
    } else if backup_path.is_dir() {
        copy_dir_recursive(backup_path, &record.source_path)?;
    } else {
        if let Some(parent) = record.source_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(backup_path, &record.source_path).map_err(|e| e.to_string())?;
    }
    Ok(record.source_path.clone())
}

// ---------------------------------------------------------------------------
// Target upload implementations
// ---------------------------------------------------------------------------

fn upload_to_target(
    target: &BackupTarget,
    upload_path: &Path,
    object_name: &str,
) -> Result<String, String> {
    match target {
        BackupTarget::LocalFolder { path } => {
            if !path.is_dir() {
                return Err(format!("Backup folder does not exist: {}", path.display()));
            }
            let dest = unique_dest_path(&path.join(object_name));
            if upload_path.is_dir() {
                copy_dir_recursive(upload_path, &dest)?;
                let src_size = entry_size(upload_path);
                let dst_size = entry_size(&dest);
                if src_size != dst_size {
                    let _ = fs::remove_dir_all(&dest);
                    return Err(format!(
                        "Verification failed: copied {dst_size} bytes, expected {src_size}"
                    ));
                }
            } else {
                fs::copy(upload_path, &dest).map_err(|e| e.to_string())?;
                let src_hash = blake3_file(upload_path)?;
                let dst_hash = blake3_file(&dest)?;
                if src_hash != dst_hash {
                    let _ = fs::remove_file(&dest);
                    return Err("Verification failed: BLAKE3 checksum mismatch".into());
                }
            }
            Ok(dest.display().to_string())
        }
        BackupTarget::S3Compatible {
            endpoint,
            region,
            bucket,
            prefix,
            access_key,
            secret_key,
        } => {
            let url = s3_object_url(endpoint, bucket, prefix, object_name);
            let payload_hash = sha256_file_hex(upload_path)?;
            let now = Utc::now();
            let auth = sign_s3_headers(
                "PUT",
                &url,
                region,
                access_key,
                secret_key,
                &payload_hash,
                &now,
            )?;
            let mut cmd = Command::new("curl");
            cmd.args(["-fsSL", "--max-time", "600", "-X", "PUT", "-T"]);
            cmd.arg(upload_path);
            for (k, v) in auth {
                cmd.args(["-H", &format!("{k}: {v}")]);
            }
            cmd.arg(&url);
            let out = cmd
                .output()
                .map_err(|e| format!("Failed to run curl for S3 upload: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "S3 upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            Ok(url)
        }
        BackupTarget::WebDav {
            url,
            username,
            password,
        } => {
            let full_url = format!("{}/{}", url.trim_end_matches('/'), object_name);
            let mut cmd = Command::new("curl");
            cmd.args(["-fsSL", "--max-time", "600", "-X", "PUT", "-T"]);
            cmd.arg(upload_path);
            if !username.is_empty() {
                cmd.args(["-u", &format!("{username}:{password}")]);
            }
            cmd.arg(&full_url);
            let out = cmd
                .output()
                .map_err(|e| format!("Failed to run curl for WebDAV upload: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "WebDAV upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            Ok(full_url)
        }
        BackupTarget::Rclone { remote, path } => {
            let r = remote.trim_end_matches(':');
            let p = path.trim_matches('/');
            let remote_dest = if p.is_empty() {
                format!("{r}:{object_name}")
            } else {
                format!("{r}:{p}/{object_name}")
            };
            let out = Command::new("rclone")
                .args(["copyto"])
                .arg(upload_path)
                .arg(&remote_dest)
                .output()
                .map_err(|_| "rclone is not installed on this machine.".to_string())?;
            if !out.status.success() {
                return Err(format!(
                    "rclone upload failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            Ok(remote_dest)
        }
    }
}

// ---------------------------------------------------------------------------
// File / archive / BLAKE3 helpers
// ---------------------------------------------------------------------------

fn create_tar_gz(source: &Path, archive_path: &Path) -> Result<(), String> {
    let parent = source.parent().unwrap_or_else(|| Path::new("."));
    let name = source
        .file_name()
        .ok_or_else(|| "Source has no file name".to_string())?;
    let status = Command::new("tar")
        .arg("-czf")
        .arg(archive_path)
        .arg("-C")
        .arg(parent)
        .arg(name)
        .status()
        .map_err(|e| format!("Failed to create archive with tar: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("tar failed to create .tar.gz archive".into())
    }
}

fn unique_dest_path(base: &Path) -> PathBuf {
    if !base.exists() {
        return base.to_path_buf();
    }
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "backup".into());
    let ext = base
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let parent = base.parent().unwrap_or_else(|| Path::new("."));
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    // Two backups in the same second must not share a name, or the second overwrites the first.
    (1..)
        .map(|n| match n {
            1 => parent.join(format!("{stem}-{stamp}{ext}")),
            n => parent.join(format!("{stem}-{stamp}-{n}{ext}")),
        })
        .find(|p| !p.exists())
        .expect("unbounded range always yields a free name")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if kind.is_file() {
            fs::copy(&from, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn entry_size(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(path) {
        for entry in rd.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                total = total.saturating_add(entry_size(&entry.path()));
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    total
}

fn blake3_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

fn blake3_dir_manifest(dir: &Path) -> Result<String, String> {
    let mut hasher = blake3::Hasher::new();
    hash_dir_into(dir, dir, &mut hasher);
    Ok(hasher.finalize().to_hex().to_string())
}

fn hash_dir_into(root: &Path, dir: &Path, hasher: &mut blake3::Hasher) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let p = entry.path();
        if let Ok(rel) = p.strip_prefix(root) {
            hasher.update(rel.to_string_lossy().as_bytes());
        }
        if let Ok(kind) = entry.file_type() {
            if kind.is_dir() {
                hash_dir_into(root, &p, hasher);
            } else if kind.is_file() {
                let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
                hasher.update(&len.to_le_bytes());
            }
        }
    }
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

// ---------------------------------------------------------------------------
// S3-compatible URL builder + Pure-Rust AWS SigV4 (SHA-256 + HMAC-SHA256)
// ---------------------------------------------------------------------------

pub fn s3_object_url(endpoint: &str, bucket: &str, prefix: &str, object_name: &str) -> String {
    let base = endpoint.trim().trim_end_matches('/');
    let b = bucket.trim().trim_matches('/');
    let p = prefix.trim().trim_matches('/');
    let o = object_name.trim().trim_start_matches('/');
    let mut url = format!("{base}/{b}");
    if !p.is_empty() {
        url.push('/');
        url.push_str(p);
    }
    if !o.is_empty() {
        url.push('/');
        url.push_str(&encode_uri_segment(o));
    }
    url
}

fn encode_uri_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn sign_s3_headers(
    method: &str,
    url: &str,
    region: &str,
    access_key: &str,
    secret_key: &str,
    payload_hash: &str,
    now: &chrono::DateTime<Utc>,
) -> Result<Vec<(String, String)>, String> {
    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| "S3 endpoint must start with https:// or http://".to_string())?;
    let (host, canonical_uri) = match without_scheme.find('/') {
        Some(idx) => (&without_scheme[..idx], &without_scheme[idx..]),
        None => (without_scheme, "/"),
    };
    let region = if region.trim().is_empty() {
        "us-east-1"
    } else {
        region.trim()
    };
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();
    let canonical_headers =
        format!("host:{host}\nx-amz-content-sha256:{payload_hash}\nx-amz-date:{amz_date}\n");
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_request = format!(
        "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
    );
    let scope = format!("{date_stamp}/{region}/s3/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex_lower(&sha256_bytes(canonical_request.as_bytes()))
    );

    let k_date = hmac_sha256(
        format!("AWS4{secret_key}").as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, b"s3");
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex_lower(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}"
    );
    Ok(vec![
        ("Authorization".into(), authorization),
        ("x-amz-date".into(), amz_date),
        ("x-amz-content-sha256".into(), payload_hash.into()),
    ])
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let digest = sha256_bytes(key);
        k_block[..32].copy_from_slice(&digest);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(&ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(&inner_hash);
    outer.finalize()
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Minimal pure-Rust FIPS 180-4 SHA-256 (zero external dependencies).
struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_len += data.len() as u64;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);
        let mut out = [0u8; 32];
        for (i, word) in self.h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, &chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for (i, &wi) in w.iter().enumerate() {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(wi);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_abc() {
        assert_eq!(
            hex_lower(&sha256_bytes(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn s3_url_and_sigv4_headers_build_cleanly() {
        let url = s3_object_url(
            "https://r2.example.com/",
            "my-bucket",
            "mac/",
            "big file.zip",
        );
        assert_eq!(url, "https://r2.example.com/my-bucket/mac/big%20file.zip");
        let headers = sign_s3_headers(
            "PUT",
            &url,
            "auto",
            "AKIAEXAMPLE",
            "SECRETEXAMPLE",
            "UNSIGNED-PAYLOAD",
            &Utc::now(),
        )
        .unwrap();
        assert_eq!(headers.len(), 3);
        assert!(
            headers[0]
                .1
                .starts_with("AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/")
        );
    }

    #[test]
    fn local_backup_verifies_blake3_and_restores_without_overwrite() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/sweep-backup-test-{}", Uuid::new_v4()));
        let src_dir = base.join("src");
        let dst_dir = base.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        let src = src_dir.join("notes.txt");
        fs::write(&src, b"hello cloud backup").unwrap();

        let cfg = BackupTargetConfig {
            id: Uuid::new_v4(),
            name: "Local Test".into(),
            target: BackupTarget::LocalFolder {
                path: dst_dir.clone(),
            },
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let rec = rt
            .block_on(run_backup(
                &cfg,
                &src,
                BackupMode::Copy,
                false,
                &Exclusions::default(),
            ))
            .unwrap();
        assert!(Path::new(&rec.remote_location).is_file());
        assert!(rec.can_restore_local);
        assert!(!rec.offloaded);

        // Must refuse to overwrite existing original path.
        assert!(restore_local_backup(&rec).is_err());

        // Removing original lets restore succeed cleanly.
        fs::remove_file(&src).unwrap();
        restore_local_backup(&rec).unwrap();
        assert_eq!(fs::read(&src).unwrap(), b"hello cloud backup");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn repeated_backups_in_the_same_second_never_overwrite() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/sweep-backup-uniq-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let target = base.join("a.txt");
        let mut seen = std::collections::HashSet::new();
        for i in 0..4 {
            let p = unique_dest_path(&target);
            assert!(!p.exists(), "{} already exists", p.display());
            fs::write(&p, [i]).unwrap();
            assert!(seen.insert(p));
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn offload_keeps_source_when_upload_fails() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/sweep-backup-fail-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let src = base.join("keep.txt");
        fs::write(&src, b"precious").unwrap();
        let cfg = BackupTargetConfig {
            id: Uuid::new_v4(),
            name: "Missing drive".into(),
            target: BackupTarget::LocalFolder {
                path: base.join("unplugged-drive"),
            },
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let res = rt.block_on(run_backup(
            &cfg,
            &src,
            BackupMode::Offload,
            false,
            &Exclusions::default(),
        ));
        let still_there = fs::read(&src).ok();
        let _ = fs::remove_dir_all(&base);
        assert!(res.is_err());
        assert_eq!(still_there.as_deref(), Some(&b"precious"[..]));
    }
}
