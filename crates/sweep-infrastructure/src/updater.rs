//! GitHub Releases auto-updater: version checking, SHA-256 verified downloads,
//! and cross-platform in-app installer launching using native OS tools (no extra TLS deps).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sweep_domain::entities::updater::{
    LATEST_RELEASE_API, ReleaseAsset, ReleaseInfo, SemVer, parse_sha256_entry,
    select_asset_for_platform,
};

/// Checks GitHub Releases for a version newer than `current_version`.
/// Returns `Ok(None)` when already up to date.
pub fn check_latest_release(current_version: &str) -> Result<Option<ReleaseInfo>, String> {
    let body = fetch_text(LATEST_RELEASE_API, current_version)?;
    parse_latest_release_json(
        &body,
        current_version,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Parses a GitHub `/releases/latest` JSON payload and compares it against `current_version`.
pub fn parse_latest_release_json(
    json: &str,
    current_version: &str,
    os: &str,
    arch: &str,
) -> Result<Option<ReleaseInfo>, String> {
    let val: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid release metadata: {e}"))?;
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Release metadata missing tag_name".to_string())?;
    let current = SemVer::parse(current_version)
        .ok_or_else(|| format!("Invalid current version: {current_version}"))?;
    let latest = SemVer::parse(tag).ok_or_else(|| format!("Invalid release tag: {tag}"))?;
    if !latest.is_newer_than(&current) {
        return Ok(None);
    }

    let assets: Vec<ReleaseAsset> = val
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    Some(ReleaseAsset {
                        name: a.get("name")?.as_str()?.to_string(),
                        download_url: a.get("browser_download_url")?.as_str()?.to_string(),
                        size: a.get("size").and_then(|s| s.as_u64()).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let asset = select_asset_for_platform(&assets, os, arch)
        .ok_or_else(|| format!("Release {tag} has no asset for {os}/{arch}"))?;
    let sha256_url = assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt")
        .map(|a| a.download_url.clone());

    let name = val
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(tag)
        .to_string();
    let notes = val
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let html_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/Eay-Core/eay-sweep/releases/latest")
        .to_string();

    Ok(Some(ReleaseInfo {
        tag: tag.to_string(),
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        name,
        notes,
        html_url,
        asset_name: asset.name.clone(),
        download_url: asset.download_url.clone(),
        asset_size: asset.size,
        sha256_url,
    }))
}

/// Downloads `info.download_url` into `dest_dir` and verifies its SHA-256 checksum
/// when `SHA256SUMS.txt` is published alongside the release.
pub fn download_and_verify(
    info: &ReleaseInfo,
    dest_dir: &Path,
    current_version: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(dest_dir).map_err(|e| format!("Could not create update folder: {e}"))?;
    let target = dest_dir.join(&info.asset_name);
    download_file(&info.download_url, &target, current_version)?;

    if let Some(sums_url) = &info.sha256_url {
        let sums = fetch_text(sums_url, current_version)?;
        if let Some(expected) = parse_sha256_entry(&sums, &info.asset_name) {
            let actual = sha256_file(&target)?;
            if actual != expected {
                let _ = fs::remove_file(&target);
                return Err(format!(
                    "SHA-256 mismatch for {}: expected {expected}, got {actual}",
                    info.asset_name
                ));
            }
        }
    }
    Ok(target)
}

/// Launches the downloaded installer / applies the update.
/// Returns `Ok(true)` if the current process should exit immediately so the updater can replace it.
pub fn install_update(artifact: &Path) -> Result<bool, String> {
    if !artifact.exists() {
        return Err(format!("Update file not found: {}", artifact.display()));
    }

    #[cfg(target_os = "windows")]
    {
        let ext = artifact
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "exe" {
            Command::new(artifact)
                .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
                .spawn()
                .map_err(|e| format!("Could not launch Windows installer: {e}"))?;
            return Ok(true);
        }
        let _ = Command::new("explorer")
            .arg(artifact.parent().unwrap_or(artifact))
            .spawn();
        Ok(false)
    }

    #[cfg(target_os = "macos")]
    {
        let extract_dir = artifact
            .parent()
            .unwrap_or_else(|| Path::new("/tmp"))
            .join("extracted");
        let _ = fs::remove_dir_all(&extract_dir);
        fs::create_dir_all(&extract_dir)
            .map_err(|e| format!("Could not create extraction folder: {e}"))?;
        let status = Command::new("ditto")
            .args(["-x", "-k"])
            .arg(artifact)
            .arg(&extract_dir)
            .status()
            .map_err(|e| format!("Could not extract update archive: {e}"))?;
        if !status.success() {
            return Err("ditto failed to extract update archive".into());
        }
        let new_app = extract_dir.join("eay-sweep.app");
        if let Some(current_app) = current_macos_app_bundle()
            && new_app.is_dir()
        {
            let pid = std::process::id();
            let script = format!(
                "while kill -0 {pid} 2>/dev/null; do sleep 0.2; done; \
                 rm -rf \"{dst}\"; \
                 ditto \"{src}\" \"{dst}\"; \
                 xattr -dr com.apple.quarantine \"{dst}\" 2>/dev/null || true; \
                 open -a \"{dst}\"",
                pid = pid,
                src = new_app.display(),
                dst = current_app.display(),
            );
            Command::new("sh")
                .args(["-c", &script])
                .spawn()
                .map_err(|e| format!("Could not spawn updater helper: {e}"))?;
            return Ok(true);
        }
        // Dev binary (`cargo run`): open the extracted bundle in Finder safely.
        let _ = Command::new("open").arg(&extract_dir).spawn();
        Ok(false)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let extract_dir = artifact
            .parent()
            .unwrap_or_else(|| Path::new("/tmp"))
            .join("extracted");
        let _ = fs::remove_dir_all(&extract_dir);
        fs::create_dir_all(&extract_dir)
            .map_err(|e| format!("Could not create extraction folder: {e}"))?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(artifact)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .map_err(|e| format!("Could not extract tarball: {e}"))?;
        if !status.success() {
            return Err("tar failed to extract update archive".into());
        }
        let new_bin = extract_dir.join("eay-sweep");
        if let Ok(exe) = std::env::current_exe()
            && new_bin.is_file()
        {
            let staged = exe.with_extension("new");
            if fs::copy(&new_bin, &staged).is_ok() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
                }
                if fs::rename(&staged, &exe).is_ok() {
                    let _ = Command::new(&exe).spawn();
                    return Ok(true);
                }
                let _ = fs::remove_file(&staged);
            }
        }
        let _ = Command::new("xdg-open").arg(&extract_dir).spawn();
        Ok(false)
    }
}

/// Returns the enclosing `.app` bundle path when running from macOS `eay-sweep.app`.
#[cfg(target_os = "macos")]
fn current_macos_app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let contents = exe.parent()?.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    let app = contents.parent()?;
    if app.extension()? == "app" {
        Some(app.to_path_buf())
    } else {
        None
    }
}

/// A helper process that never flashes a console window on Windows (the release app has none).
fn quiet(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn fetch_text(url: &str, current_version: &str) -> Result<String, String> {
    let ua = format!("eay-sweep/{current_version}");
    let out = quiet("curl")
        .args([
            "-fsSL",
            "--max-time",
            "15",
            "-H",
            "Accept: application/vnd.github+json",
            "-H",
            &format!("User-Agent: {ua}"),
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to run curl: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Update check failed: {}", err.trim()));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("Non-UTF8 response: {e}"))
}

fn download_file(url: &str, dest: &Path, current_version: &str) -> Result<(), String> {
    let ua = format!("eay-sweep/{current_version}");
    let out = quiet("curl")
        .args([
            "-fsSL",
            "--max-time",
            "180",
            "-H",
            &format!("User-Agent: {ua}"),
            "-o",
        ])
        .arg(dest)
        .arg(url)
        .output()
        .map_err(|e| format!("Failed to download update: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("Download failed: {}", err.trim()));
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    {
        let out = quiet("certutil")
            .args(["-hashfile"])
            .arg(path)
            .arg("SHA256")
            .output()
            .map_err(|e| format!("Failed to run certutil: {e}"))?;
        if !out.status.success() {
            return Err("certutil SHA256 failed".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.len() == 64 && compact.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Ok(compact.to_ascii_lowercase());
            }
        }
        Err("Could not parse certutil SHA256 output".into())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let out = Command::new("shasum")
            .args(["-a", "256"])
            .arg(path)
            .output()
            .map_err(|e| format!("Failed to run shasum: {e}"))?;
        if !out.status.success() {
            return Err("shasum failed".into());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.split_whitespace()
            .next()
            .filter(|h| h.len() == 64)
            .map(|h| h.to_ascii_lowercase())
            .ok_or_else(|| "Could not parse shasum output".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_release_and_detects_newer_version() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "name": "eay-sweep v0.2.0",
            "body": "Auto-updater and explorer.",
            "html_url": "https://github.com/Eay-Core/eay-sweep/releases/tag/v0.2.0",
            "assets": [
                {"name": "eay-sweep-v0.2.0-macos-arm64.zip", "browser_download_url": "https://example/mac.zip", "size": 123},
                {"name": "eay-sweep-v0.2.0-windows-x64-setup.exe", "browser_download_url": "https://example/setup.exe", "size": 456},
                {"name": "SHA256SUMS.txt", "browser_download_url": "https://example/sums.txt", "size": 99}
            ]
        }"#;
        let info = parse_latest_release_json(json, "0.1.1", "windows", "x86_64")
            .unwrap()
            .unwrap();
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.asset_name, "eay-sweep-v0.2.0-windows-x64-setup.exe");
        assert!(info.sha256_url.is_some());

        let none = parse_latest_release_json(json, "0.2.0", "windows", "x86_64").unwrap();
        assert!(none.is_none());
    }
}
