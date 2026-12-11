use crate::ports::{AppError, FileScannerPort};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sweep_domain::entities::scan_report::{JunkCandidate, ScanReport, SizedPath};
use sweep_domain::services::junk::classify_dir;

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
        let scanner = self.scanner.clone();
        let root = root.to_path_buf();
        tokio::task::spawn_blocking(move || {
            Ok(scanner
                .summarize_directory(&root, TOP_FILES)?
                .into_report(root))
        })
        .await
        .map_err(|e| AppError::Io(e.to_string()))?
    }
}

/// Aggregate of one directory subtree. Scanners fold the tree bottom-up with it, so memory
/// is bounded by tree depth x parallelism (plus `top_files` paths each), not by file count.
#[derive(Debug, Default)]
pub struct DirSummary {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    top_files: usize,
    /// Largest files, sorted descending, at most `top_files`.
    largest: Vec<SizedPath>,
    /// Outermost junk dirs in this subtree.
    junk: Vec<JunkCandidate>,
    /// Immediate entries with their sizes; only tracked for the scan root.
    entries: Option<Vec<SizedPath>>,
}

impl DirSummary {
    /// An empty summary for a subtree below the root.
    pub fn new(top_files: usize) -> Self {
        Self {
            top_files,
            ..Self::default()
        }
    }

    /// An empty summary for the scan root, which also records its immediate entries.
    pub fn root(top_files: usize) -> Self {
        Self {
            entries: Some(Vec::new()),
            ..Self::new(top_files)
        }
    }

    /// An empty partial summary for siblings of this directory's children (root-ness included).
    pub fn sibling(&self) -> Self {
        let mut s = Self::new(self.top_files);
        s.entries = self.entries.as_ref().map(|_| Vec::new());
        s
    }

    /// Adds a non-directory entry. `path` is only called if the file makes the top list
    /// (or this is the root), so most files cost no allocation.
    pub fn add_file(&mut self, size: u64, path: impl FnOnce() -> PathBuf) {
        self.files += 1;
        self.bytes += size;
        let qualifies = self.top_files > 0
            && (self.largest.len() < self.top_files
                || self.largest.last().is_some_and(|min| size > min.bytes));
        if qualifies || self.entries.is_some() {
            let path = path();
            if let Some(entries) = &mut self.entries {
                entries.push(SizedPath {
                    path: path.clone(),
                    bytes: size,
                });
            }
            if qualifies {
                self.insert_largest(SizedPath { path, bytes: size });
            }
        }
    }

    /// Absorbs a fully summarized child directory. `parent_has_cargo_toml` tells whether
    /// this directory (the child's parent) contains a `Cargo.toml`.
    pub fn add_dir(&mut self, path: PathBuf, mut child: DirSummary, parent_has_cargo_toml: bool) {
        let kind = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| classify_dir(n, parent_has_cargo_toml));
        if let Some(entries) = &mut self.entries {
            entries.push(SizedPath {
                path: path.clone(),
                bytes: child.bytes,
            });
        }
        self.dirs += 1;
        match kind {
            // Junk nested inside junk is folded into the outermost one.
            Some(kind) => self.junk.push(JunkCandidate {
                path,
                kind,
                bytes: child.bytes,
            }),
            None => self.junk.append(&mut child.junk),
        }
        self.absorb(child);
    }

    /// Combines two partial summaries of siblings within the same directory.
    pub fn merge(mut self, other: DirSummary) -> DirSummary {
        self.junk.extend(other.junk);
        if let (Some(a), Some(b)) = (&mut self.entries, other.entries.as_ref()) {
            a.extend(b.iter().cloned());
        }
        self.top_files = self.top_files.max(other.top_files);
        self.absorb(DirSummary {
            dirs: other.dirs,
            files: other.files,
            bytes: other.bytes,
            largest: other.largest,
            ..DirSummary::default()
        });
        self
    }

    fn absorb(&mut self, child: DirSummary) {
        self.bytes += child.bytes;
        self.files += child.files;
        self.dirs += child.dirs;
        for f in child.largest {
            if self.largest.len() < self.top_files
                || self.largest.last().is_some_and(|min| f.bytes > min.bytes)
            {
                self.insert_largest(f);
            }
        }
    }

    fn insert_largest(&mut self, f: SizedPath) {
        let at = self.largest.partition_point(|x| x.bytes >= f.bytes);
        self.largest.insert(at, f);
        self.largest.truncate(self.top_files);
    }

    pub fn into_report(self, root: PathBuf) -> ScanReport {
        let by_size =
            |a: &SizedPath, b: &SizedPath| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path));
        let mut children = self.entries.unwrap_or_default();
        children.sort_unstable_by(by_size);
        let mut largest_files = self.largest;
        largest_files.sort_by(by_size);
        let mut junk = self.junk;
        junk.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        ScanReport {
            root,
            total_bytes: self.bytes,
            file_count: self.files,
            dir_count: self.dirs,
            children,
            largest_files,
            junk,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::services::junk::JunkKind;

    /// Folds an in-memory tree like a real scanner would. Each node is
    /// (name, file size or None for a dir, children).
    struct Node(&'static str, Option<u64>, Vec<Node>);

    fn fold(dir: &Path, kids: &[Node], top: usize, root: bool) -> DirSummary {
        let mut s = if root {
            DirSummary::root(top)
        } else {
            DirSummary::new(top)
        };
        let has_cargo = kids.iter().any(|k| k.0 == "Cargo.toml");
        for Node(name, size, sub) in kids {
            let path = dir.join(name);
            match size {
                Some(size) => s.add_file(*size, || path),
                None => {
                    let child = fold(&path, sub, top, false);
                    s.add_dir(path, child, has_cargo);
                }
            }
        }
        s
    }

    fn report(kids: &[Node], top: usize) -> ScanReport {
        fold(Path::new("/r"), kids, top, true).into_report(PathBuf::from("/r"))
    }

    fn f(name: &'static str, size: u64) -> Node {
        Node(name, Some(size), vec![])
    }

    fn d(name: &'static str, kids: Vec<Node>) -> Node {
        Node(name, None, kids)
    }

    #[test]
    fn aggregates_totals_children_largest_and_junk() {
        let r = report(
            &[
                d(
                    "app",
                    vec![f("Cargo.toml", 1), d("target", vec![f("big.rlib", 500)])],
                ),
                d(
                    "web",
                    vec![d(
                        "node_modules",
                        vec![d(
                            "a",
                            vec![f("index.js", 30), d("node_modules", vec![f("b.js", 20)])],
                        )],
                    )],
                ),
                d("notes", vec![d("target", vec![f("plan.txt", 7)])]),
                f("readme.md", 2),
            ],
            2,
        );
        assert_eq!((r.total_bytes, r.file_count, r.dir_count), (560, 6, 8));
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
        let top: Vec<u64> = r.largest_files.iter().map(|f| f.bytes).collect();
        assert_eq!(top, [500, 30]);
        // Nested node_modules folds into the outer one; `notes/target` has no Cargo.toml.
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

    #[test]
    fn junk_inside_non_junk_target_is_kept() {
        let r = report(
            &[d(
                "notes",
                vec![d("target", vec![d("node_modules", vec![f("a.js", 9)])])],
            )],
            5,
        );
        assert_eq!(r.junk.len(), 1);
        assert_eq!(
            r.junk[0].path,
            PathBuf::from("/r/notes/target/node_modules")
        );
    }

    #[test]
    fn merge_of_sibling_partials_matches_sequential() {
        let mut a = DirSummary::new(2);
        a.add_file(5, || "/r/a".into());
        a.add_file(1, || "/r/b".into());
        let mut b = DirSummary::new(2);
        b.add_file(9, || "/r/c".into());
        let m = a.merge(b);
        assert_eq!((m.bytes, m.files), (15, 3));
        let top: Vec<u64> = m.largest.iter().map(|f| f.bytes).collect();
        assert_eq!(top, [9, 5]);
    }
}
