use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::path::PathBuf;

/// Current GitHub repository hosting `eay-sweep` releases.
pub const RELEASES_REPO: &str = "Eay-Core/eay-sweep";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/Eay-Core/eay-sweep/releases/latest";

/// Minimal semantic version (`major.minor.patch[-pre]`) for comparing release tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
            _ => (s, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_newer_than(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Greater
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                // A stable release is newer than a prerelease of the same core version.
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Metadata for a downloadable release asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

/// Information about a newer release available on GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub download_url: String,
    pub asset_size: u64,
    pub sha256_url: Option<String>,
}

/// Live state of the in-app auto-updater.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading(ReleaseInfo),
    ReadyToInstall {
        info: ReleaseInfo,
        path: PathBuf,
    },
    Installing(String),
    Error(String),
}

/// Picks the best release asset for `(os, arch)`.
/// Prefers the Inno Setup installer (`-setup.exe`) on Windows over the portable zip.
pub fn select_asset_for_platform<'a>(
    assets: &'a [ReleaseAsset],
    os: &str,
    arch: &str,
) -> Option<&'a ReleaseAsset> {
    let preferred: &[&str] = match (os, arch) {
        ("macos", "aarch64") => &["macos-arm64.zip"],
        ("macos", _) => &["macos-x64.zip", "macos-arm64.zip"],
        ("windows", _) => &["windows-x64-setup.exe", "windows-x64.zip"],
        ("linux", _) => &["linux-x64.tar.gz"],
        _ => &[],
    };
    for suffix in preferred {
        if let Some(a) = assets.iter().find(|a| a.name.ends_with(suffix)) {
            return Some(a);
        }
    }
    None
}

/// Extracts the expected lowercase hex SHA-256 digest for `asset_name` from `SHA256SUMS.txt`.
pub fn parse_sha256_entry(sums_txt: &str, asset_name: &str) -> Option<String> {
    for line in sums_txt.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_orders_releases_and_prereleases() {
        let v011 = SemVer::parse("0.1.1").unwrap();
        let v020_rc = SemVer::parse("v0.2.0-rc.1").unwrap();
        let v020 = SemVer::parse("v0.2.0").unwrap();
        assert!(v020_rc.is_newer_than(&v011));
        assert!(v020.is_newer_than(&v020_rc));
        assert!(!v011.is_newer_than(&v020));
        assert_eq!(v020, SemVer::parse("0.2.0").unwrap());
    }

    #[test]
    fn selects_windows_installer_over_portable_zip() {
        let assets = vec![
            ReleaseAsset {
                name: "eay-sweep-v0.2.0-windows-x64.zip".into(),
                download_url: "https://example/zip".into(),
                size: 100,
            },
            ReleaseAsset {
                name: "eay-sweep-v0.2.0-windows-x64-setup.exe".into(),
                download_url: "https://example/setup".into(),
                size: 200,
            },
        ];
        let picked = select_asset_for_platform(&assets, "windows", "x86_64").unwrap();
        assert_eq!(picked.name, "eay-sweep-v0.2.0-windows-x64-setup.exe");
    }

    #[test]
    fn parses_sha256sums_line() {
        let hash = "a".repeat(64);
        let sums = format!("{hash}  eay-sweep-v0.2.0-macos-arm64.zip\n");
        assert_eq!(
            parse_sha256_entry(&sums, "eay-sweep-v0.2.0-macos-arm64.zip").as_deref(),
            Some(hash.as_str())
        );
        assert!(parse_sha256_entry(&sums, "other.zip").is_none());
    }
}
