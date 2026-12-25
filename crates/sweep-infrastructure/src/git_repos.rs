//! Scans a workspace folder for Git repositories, idle age, and regenerable build folders.

use crate::scanner::disk_size;
use rayon::prelude::*;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use sweep_domain::entities::repo::{GitRepoEntry, RepoArtifact};
use sweep_domain::services::junk::{Markers, classify_dir};
use sweep_domain::value_objects::exclusions::Exclusions;

const MAX_SCAN_DEPTH: usize = 5;

/// Finds Git repositories under `root` and measures regenerable build artifacts inside each.
/// Never modifies or enters `.git/` internals.
pub fn scan_git_repos(root: &Path, exclusions: &Exclusions) -> Vec<GitRepoEntry> {
    let mut repo_paths = Vec::new();
    collect_repos(root, 0, exclusions, &mut repo_paths);

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut entries: Vec<GitRepoEntry> = repo_paths
        .into_par_iter()
        .filter_map(|path| inspect_repo(&path, now, exclusions))
        .collect();

    entries.sort_by(|a, b| {
        b.reclaimable_bytes()
            .cmp(&a.reclaimable_bytes())
            .then_with(|| b.idle_days.cmp(&a.idle_days))
    });
    entries
}

fn collect_repos(dir: &Path, depth: usize, exclusions: &Exclusions, out: &mut Vec<PathBuf>) {
    if depth > MAX_SCAN_DEPTH || exclusions.contains(dir) {
        return;
    }
    let git_entry = dir.join(".git");
    if git_entry.exists() {
        out.push(dir.to_path_buf());
        // Still allow nested submodules/sub-repos? Skip deep recursion to stay fast.
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_dir() || ft.is_symlink() {
            continue;
        }
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if matches!(
            name_s.as_ref(),
            ".git" | "node_modules" | "target" | ".venv" | "venv" | "DerivedData" | "Library"
        ) {
            continue;
        }
        collect_repos(&entry.path(), depth + 1, exclusions, out);
    }
}

fn inspect_repo(repo_path: &Path, now_unix: i64, exclusions: &Exclusions) -> Option<GitRepoEntry> {
    let name = repo_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| repo_path.display().to_string());

    let branch = read_branch(repo_path);
    let last_activity_unix = last_git_activity(repo_path);
    let idle_days = now_unix.saturating_sub(last_activity_unix).max(0) as u64 / 86_400;

    let mut artifacts = Vec::new();
    collect_artifacts(repo_path, 0, &mut artifacts);
    artifacts.retain(|a: &RepoArtifact| !exclusions.blocks(&a.path));
    artifacts.sort_by_key(|b| std::cmp::Reverse(b.bytes));

    Some(GitRepoEntry {
        name,
        path: repo_path.to_path_buf(),
        last_activity_unix,
        idle_days,
        branch,
        artifacts,
    })
}

fn read_branch(repo_path: &Path) -> Option<String> {
    let head = fs::read_to_string(repo_path.join(".git/HEAD")).ok()?;
    let trimmed = head.trim();
    if let Some(rest) = trimmed.strip_prefix("ref: refs/heads/") {
        return Some(rest.to_string());
    }
    Some(trimmed.chars().take(8).collect())
}

fn last_git_activity(repo_path: &Path) -> i64 {
    let candidates = [
        repo_path.join(".git/logs/HEAD"),
        repo_path.join(".git/index"),
        repo_path.join(".git/HEAD"),
        repo_path.to_path_buf(),
    ];
    let mut best = 0i64;
    for path in candidates {
        if let Ok(meta) = fs::metadata(&path)
            && let Ok(mtime) = meta.modified()
            && let Ok(dur) = mtime.duration_since(UNIX_EPOCH)
        {
            best = best.max(dur.as_secs() as i64);
        }
    }
    best
}

fn collect_artifacts(dir: &Path, depth: usize, out: &mut Vec<RepoArtifact>) {
    if depth > 2 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut siblings = Markers::default();
    let mut subdirs = Vec::new();
    for entry in rd.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        let name_s = name.to_string_lossy();
        if ft.is_file() {
            siblings.insert(Markers::from_file_name(&name_s));
        } else if ft.is_dir() && !ft.is_symlink() && name_s != ".git" {
            subdirs.push(entry.path());
        }
    }

    for sub in subdirs {
        let mut contents = Markers::default();
        if let Ok(inner) = fs::read_dir(&sub) {
            for e in inner.flatten().take(16) {
                contents.insert(Markers::from_file_name(&e.file_name().to_string_lossy()));
            }
        }
        if let Some(kind) = classify_dir(&sub, siblings, contents)
            && !kind.is_global_cache()
        {
            let bytes = dir_size(&sub);
            if bytes > 0 {
                out.push(RepoArtifact {
                    path: sub,
                    label: kind.label().to_string(),
                    bytes,
                });
            }
            continue;
        }
        collect_artifacts(&sub, depth + 1, out);
    }
}

/// Bytes `root` occupies on disk, counted like the scanner does. Safe to call from rayon
/// tasks: jwalk gives up when the thread pool is busy, which read as an empty folder.
pub(crate) fn dir_size(root: &Path) -> u64 {
    size_under(root, &Mutex::new(HashSet::new()))
}

fn size_under(dir: &Path, seen: &Mutex<HashSet<(u64, u64)>>) -> u64 {
    let Ok(read) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    let mut subdirs = Vec::new();
    for entry in read.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            subdirs.push(entry.path());
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            total += disk_size(&meta, seen);
        }
    }
    total + subdirs.par_iter().map(|d| size_under(d, seen)).sum::<u64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_repo_and_its_build_artifacts_only() {
        let base = std::env::temp_dir().join(format!("sweep-git-repos-{}", uuid::Uuid::new_v4()));
        let repo = base.join("demo-rust");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(repo.join("target/debug")).unwrap();
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(repo.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
        fs::write(repo.join("target/debug/bin"), vec![1u8; 4096]).unwrap();
        fs::write(repo.join("src/main.rs"), "fn main() {}").unwrap();

        let repos = scan_git_repos(&base, &Exclusions::default());
        let _ = fs::remove_dir_all(&base);

        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "demo-rust");
        assert_eq!(repos[0].branch.as_deref(), Some("main"));
        assert_eq!(repos[0].artifacts.len(), 1);
        assert_eq!(repos[0].artifacts[0].label, "Rust target/");
        assert!(repos[0].artifacts[0].bytes >= 4096);
    }

    #[test]
    fn sizes_folders_from_inside_a_busy_thread_pool() {
        let base = std::env::temp_dir().join(format!("sweep-dir-size-{}", uuid::Uuid::new_v4()));
        let dirs: Vec<_> = (0..64).map(|i| base.join(i.to_string())).collect();
        for d in &dirs {
            fs::create_dir_all(d.join("sub")).unwrap();
            fs::write(d.join("sub/a"), vec![1u8; 8192]).unwrap();
            fs::hard_link(d.join("sub/a"), d.join("b")).unwrap();
        }
        let sizes: Vec<u64> = dirs.par_iter().map(|d| dir_size(d)).collect();
        let _ = fs::remove_dir_all(&base);

        assert!(sizes.iter().all(|s| *s >= 8192), "{sizes:?}");
        // The second name of a hard-linked file takes no extra space.
        #[cfg(unix)]
        assert!(sizes.iter().all(|s| *s < 16384), "{sizes:?}");
    }
}
