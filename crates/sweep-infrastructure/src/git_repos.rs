//! Scans a workspace folder for Git repositories, idle age, and regenerable build folders.

use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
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

pub(crate) fn dir_size(root: &Path) -> u64 {
    let mut total = 0u64;
    for entry in jwalk::WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if entry.file_type().is_file()
            && let Ok(meta) = entry.metadata()
        {
            total = total.saturating_add(meta.len());
        }
    }
    total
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
}
