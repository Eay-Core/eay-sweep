//! Deep developer & AI model cache scanner (Ollama, HuggingFace, LM Studio, Xcode, Docker, package caches).

use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use sweep_domain::entities::dev_deep::{DeepCategory, DeepCleanItem, DeepDevReport, DockerDiskRow};
use sweep_domain::value_objects::exclusions::Exclusions;

struct Candidate {
    category: DeepCategory,
    label: String,
    path: PathBuf,
    detail: String,
}

/// Scans well-known AI model weights, Xcode/Simulator caches, global dev caches, and Docker usage.
pub fn scan_deep_dev(exclusions: &Exclusions) -> DeepDevReport {
    let mut candidates = Vec::new();

    if let Some(home) = home_dir() {
        // AI models
        collect_ollama(&home, &mut candidates);
        collect_dir_children(
            &home.join(".cache/huggingface/hub"),
            "models--",
            DeepCategory::AiModels,
            "HuggingFace",
            &mut candidates,
        );
        for lm in [
            home.join(".lmstudio/models"),
            home.join(".cache/lm-studio/models"),
        ] {
            push_if_dir(
                &mut candidates,
                DeepCategory::AiModels,
                "LM Studio models",
                lm,
                "Local GGUF/MLX weights",
            );
        }
        push_if_dir(
            &mut candidates,
            DeepCategory::AiModels,
            "Whisper models",
            home.join(".cache/whisper"),
            "Cached speech recognition weights",
        );
        push_if_dir(
            &mut candidates,
            DeepCategory::AiModels,
            "PyTorch Hub cache",
            home.join(".cache/torch/hub"),
            "Cached Torch model checkpoints",
        );

        // Xcode & iOS Simulators (macOS)
        #[cfg(target_os = "macos")]
        {
            let dev = home.join("Library/Developer");
            push_if_dir(
                &mut candidates,
                DeepCategory::XcodeSimulators,
                "Xcode DerivedData",
                dev.join("Xcode/DerivedData"),
                "Rebuildable Xcode build products & index",
            );
            push_if_dir(
                &mut candidates,
                DeepCategory::XcodeSimulators,
                "Xcode Archives",
                dev.join("Xcode/Archives"),
                "Old signed app archives",
            );
            push_if_dir(
                &mut candidates,
                DeepCategory::XcodeSimulators,
                "iOS DeviceSupport",
                dev.join("Xcode/iOS DeviceSupport"),
                "Old device debug symbols",
            );
            push_if_dir(
                &mut candidates,
                DeepCategory::XcodeSimulators,
                "CoreSimulator Caches",
                dev.join("CoreSimulator/Caches"),
                "Simulator runtime dyld caches",
            );
            push_if_dir(
                &mut candidates,
                DeepCategory::XcodeSimulators,
                "CoreSimulator Devices",
                dev.join("CoreSimulator/Devices"),
                "Installed simulator data & apps",
            );
            push_if_dir(
                &mut candidates,
                DeepCategory::PackageCaches,
                "Homebrew cache",
                home.join("Library/Caches/Homebrew"),
                "Downloaded bottles and formula tarballs",
            );
        }

        // Cross-platform global package caches
        push_if_dir(
            &mut candidates,
            DeepCategory::PackageCaches,
            "uv cache",
            home.join(".cache/uv"),
            "Cached Python wheels & archives",
        );
        push_if_dir(
            &mut candidates,
            DeepCategory::PackageCaches,
            "Cargo registry cache",
            home.join(".cargo/registry/cache"),
            "Downloaded crate .crate archives",
        );
        push_if_dir(
            &mut candidates,
            DeepCategory::PackageCaches,
            "pip cache",
            home.join(".cache/pip"),
            "Cached Python packages",
        );
        push_if_dir(
            &mut candidates,
            DeepCategory::PackageCaches,
            "npm cache",
            home.join(".npm"),
            "Global npm download cache",
        );
    }

    #[cfg(windows)]
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let base = PathBuf::from(local_app_data);
        push_if_dir(
            &mut candidates,
            DeepCategory::PackageCaches,
            "uv cache (Windows)",
            base.join("uv/cache"),
            "Cached Python wheels & archives",
        );
    }

    candidates.retain(|c| !exclusions.blocks(&c.path));
    let mut items: Vec<DeepCleanItem> = candidates
        .into_par_iter()
        .filter_map(|c| {
            let size_bytes = crate::git_repos::dir_size(&c.path);
            if size_bytes == 0 {
                return None;
            }
            Some(DeepCleanItem {
                id: c.path.to_string_lossy().into_owned(),
                category: c.category,
                label: c.label,
                path: c.path,
                size_bytes,
                detail: c.detail,
            })
        })
        .collect();

    items.sort_by_key(|i| std::cmp::Reverse(i.size_bytes));

    let (docker_available, docker_rows) = probe_docker();
    DeepDevReport {
        items,
        docker_available,
        docker_rows,
    }
}

/// Runs `docker builder prune -f` to reclaim unused BuildKit cache without deleting volumes.
pub fn prune_docker_build_cache() -> Result<String, String> {
    let out = Command::new("docker")
        .args(["builder", "prune", "-f"])
        .output()
        .map_err(|e| format!("Could not run docker: {e}"))?;
    if out.status.success() {
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let last = text
            .lines()
            .last()
            .unwrap_or("Build cache pruned")
            .to_string();
        Ok(last)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn collect_ollama(home: &Path, out: &mut Vec<Candidate>) {
    let blobs = home.join(".ollama/models/blobs");
    if blobs.is_dir() {
        push_if_dir(
            out,
            DeepCategory::AiModels,
            "Ollama models",
            blobs,
            "Local LLM model blobs",
        );
    } else {
        push_if_dir(
            out,
            DeepCategory::AiModels,
            "Ollama models",
            home.join(".ollama/models"),
            "Local LLM model store",
        );
    }
}

fn collect_dir_children(
    parent: &Path,
    prefix: &str,
    category: DeepCategory,
    source: &str,
    out: &mut Vec<Candidate>,
) {
    let Ok(rd) = fs::read_dir(parent) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(prefix) {
            continue;
        }
        let pretty = name
            .strip_prefix(prefix)
            .unwrap_or(&name)
            .replace("--", "/");
        out.push(Candidate {
            category,
            label: format!("{source}: {pretty}"),
            path,
            detail: format!("Cached {source} model repository"),
        });
    }
}

fn push_if_dir(
    out: &mut Vec<Candidate>,
    category: DeepCategory,
    label: &str,
    path: PathBuf,
    detail: &str,
) {
    if path.is_dir() {
        out.push(Candidate {
            category,
            label: label.to_string(),
            path,
            detail: detail.to_string(),
        });
    }
}

fn probe_docker() -> (bool, Vec<DockerDiskRow>) {
    let Ok(out) = Command::new("docker")
        .args([
            "system",
            "df",
            "--format",
            "{{.Type}}|{{.Size}}|{{.Reclaimable}}",
        ])
        .output()
    else {
        return (false, Vec::new());
    };
    if !out.status.success() {
        return (false, Vec::new());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let rows = stdout
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('|');
            let kind = parts.next()?.trim().to_string();
            let size = parts.next()?.trim().to_string();
            let reclaimable = parts.next()?.trim().to_string();
            (!kind.is_empty()).then_some(DockerDiskRow {
                kind,
                size,
                reclaimable,
            })
        })
        .collect();
    (true, rows)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
