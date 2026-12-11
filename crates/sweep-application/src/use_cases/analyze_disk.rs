use crate::ports::{AppError, FileScannerPort, ScannedFile};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sweep_domain::entities::scan_report::{JunkCandidate, ScanReport, SizedPath};
use sweep_domain::services::junk::{JunkKind, classify_dir};

/// How many of the largest files a report keeps.
pub const TOP_FILES: usize = 50;

/// Read-only disk analysis: scans a directory tree and builds a [`ScanReport`].
pub struct AnalyzeDiskUseCase {
    scanner: Arc<dyn FileScannerPort>,
}

impl AnalyzeDiskUseCase {
    pub fn new(scanner: Arc<dyn FileScannerPort>) -> Self {
        Self { scanner }
    }

    pub async fn analyze(&self, root: &Path) -> Result<ScanReport, AppError> {
        let files = self.scanner.scan_directory(root).await?;
        Ok(build_report(root, &files, TOP_FILES))
    }
}

/// Aggregates a flat scan into totals, per-child sizes, the largest files and junk dirs.
/// `files` must not contain `root` itself.
pub fn build_report(root: &Path, files: &[ScannedFile], top_files: usize) -> ScanReport {
    let file_paths: HashSet<&Path> = files
        .iter()
        .filter(|f| !f.is_dir)
        .map(|f| f.path.as_path())
        .collect();

    let mut junk: HashMap<&Path, (JunkKind, u64)> = files
        .iter()
        .filter(|f| f.is_dir)
        .filter_map(|f| {
            let name = f.path.file_name()?.to_str()?;
            let cargo = f.path.parent()?.join("Cargo.toml");
            let kind = classify_dir(name, file_paths.contains(cargo.as_path()))?;
            Some((f.path.as_path(), (kind, 0)))
        })
        .collect();
    // Fold nested junk (e.g. node_modules inside node_modules) into the outermost match.
    let nested: Vec<&Path> = junk
        .keys()
        .filter(|p| p.ancestors().skip(1).any(|a| junk.contains_key(a)))
        .copied()
        .collect();
    for p in nested {
        junk.remove(p);
    }

    let mut report = ScanReport {
        root: root.to_path_buf(),
        ..ScanReport::default()
    };
    let mut children: HashMap<PathBuf, u64> = HashMap::new();
    let mut largest: Vec<SizedPath> = Vec::new();
    for f in files {
        if let Some(first) = f
            .path
            .strip_prefix(root)
            .ok()
            .and_then(|r| r.components().next())
        {
            *children.entry(root.join(first)).or_default() += f.size;
        }
        if f.is_dir {
            report.dir_count += 1;
            continue;
        }
        report.file_count += 1;
        report.total_bytes += f.size;
        largest.push(SizedPath {
            path: f.path.clone(),
            bytes: f.size,
        });
        if let Some(owner) = f.path.ancestors().skip(1).find(|a| junk.contains_key(a))
            && let Some((_, bytes)) = junk.get_mut(owner)
        {
            *bytes += f.size;
        }
    }

    largest.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    largest.truncate(top_files);
    report.largest_files = largest;

    report.children = children
        .into_iter()
        .map(|(path, bytes)| SizedPath { path, bytes })
        .collect();
    report
        .children
        .sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));

    report.junk = junk
        .into_iter()
        .map(|(path, (kind, bytes))| JunkCandidate {
            path: path.to_path_buf(),
            kind,
            bytes,
        })
        .collect();
    report
        .junk
        .sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(p: &str, size: u64) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from(p),
            size,
            modified_unix: 0,
            is_dir: false,
        }
    }

    fn dir(p: &str) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from(p),
            size: 0,
            modified_unix: 0,
            is_dir: true,
        }
    }

    #[test]
    fn aggregates_totals_children_largest_and_junk() {
        let files = vec![
            dir("/r/app"),
            file("/r/app/Cargo.toml", 1),
            dir("/r/app/target"),
            file("/r/app/target/big.rlib", 500),
            dir("/r/web"),
            dir("/r/web/node_modules"),
            dir("/r/web/node_modules/a/node_modules"),
            file("/r/web/node_modules/a/index.js", 30),
            file("/r/web/node_modules/a/node_modules/b.js", 20),
            dir("/r/notes/target"),
            file("/r/notes/target/plan.txt", 7),
            file("/r/readme.md", 2),
        ];
        let r = build_report(Path::new("/r"), &files, 2);

        assert_eq!(r.total_bytes, 560);
        assert_eq!(r.file_count, 6);
        assert_eq!(r.dir_count, 6);
        let children: Vec<(&str, u64)> = r
            .children
            .iter()
            .map(|c| (c.path.to_str().unwrap(), c.bytes))
            .collect();
        assert_eq!(
            children,
            [
                ("/r/app", 501),
                ("/r/web", 50),
                ("/r/notes", 7),
                ("/r/readme.md", 2)
            ]
        );
        assert_eq!(r.largest_files.len(), 2);
        assert_eq!(r.largest_files[0].bytes, 500);

        // Nested node_modules is folded into the outer one; `notes/target` has no Cargo.toml.
        let junk: Vec<(&str, JunkKind, u64)> = r
            .junk
            .iter()
            .map(|j| (j.path.to_str().unwrap(), j.kind, j.bytes))
            .collect();
        assert_eq!(
            junk,
            [
                ("/r/app/target", JunkKind::RustTarget, 500),
                ("/r/web/node_modules", JunkKind::NodeModules, 50),
            ]
        );
    }
}
