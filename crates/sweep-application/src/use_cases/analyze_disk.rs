use crate::ports::{AppError, FileScannerPort};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sweep_domain::entities::scan_report::{
    CategoryStat, JunkCandidate, LanguageStat, ScanReport, SizedPath,
};
use sweep_domain::services::file_kind::{FileCategory, Language, categorize};
use sweep_domain::services::junk::{Markers, classify_dir};

/// How many of the largest files a report keeps.
pub const TOP_FILES: usize = 50;
/// How many unreadable folder paths a report keeps (the count is always exact).
const UNREADABLE_SAMPLE: usize = 50;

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

/// (bytes, files)
type Tally = (u64, u64);

/// Aggregate of one directory subtree. Scanners fold the tree bottom-up with it, so memory
/// is bounded by tree depth x parallelism (plus `top_files` paths each), not by file count.
///
/// Within one directory, add all files before any subdirectory: junk classification of a
/// subdirectory looks at the marker files (e.g. `Cargo.toml`) next to it.
#[derive(Debug, Default, Clone)]
pub struct DirSummary {
    pub bytes: u64,
    pub files: u64,
    pub dirs: u64,
    top_files: usize,
    /// Marker files directly in this directory (not in subdirectories).
    markers: Markers,
    /// Largest files, sorted descending, at most `top_files`.
    largest: Vec<SizedPath>,
    /// Outermost junk dirs in this subtree.
    junk: Vec<JunkCandidate>,
    categories: [Tally; FileCategory::ALL.len()],
    /// Source files outside junk dirs, so dependencies don't drown out your own code.
    languages: [Tally; Language::ALL.len()],
    /// Immediate entries with their sizes; only tracked for folders that get their own report.
    entries: Option<Vec<SizedPath>>,
    unreadable: Vec<PathBuf>,
    unreadable_count: u64,
}

impl DirSummary {
    /// An empty summary for a subtree below the root.
    pub fn new(top_files: usize) -> Self {
        Self {
            top_files,
            ..Self::default()
        }
    }

    /// An empty summary for a folder that gets its own report: also records its immediate entries.
    pub fn root(top_files: usize) -> Self {
        Self {
            entries: Some(Vec::new()),
            ..Self::new(top_files)
        }
    }

    /// An empty partial summary for a share of this directory's subdirectories, carrying
    /// this directory's markers and root-ness. Combine partials with [`DirSummary::merge`].
    pub fn sibling(&self) -> Self {
        let mut s = Self::new(self.top_files);
        s.markers = self.markers;
        s.entries = self.entries.as_ref().map(|_| Vec::new());
        s
    }

    /// Adds a non-directory entry. `path` is only called if the file makes the top list
    /// (or this is the root), so most files cost no allocation.
    pub fn add_file(&mut self, name: &str, size: u64, path: impl FnOnce() -> PathBuf) {
        self.files += 1;
        self.bytes += size;
        self.markers.insert(Markers::from_file_name(name));
        let (category, language) = categorize(name);
        tally(&mut self.categories[category.index()], size, 1);
        if let Some(lang) = language {
            tally(&mut self.languages[lang.index()], size, 1);
        }
        let qualifies = self.top_files > 0
            && (self.largest.len() < self.top_files
                || self.largest.last().is_some_and(|min| size > min.bytes));
        if qualifies || self.entries.is_some() {
            let path = path();
            if let Some(entries) = &mut self.entries {
                entries.push(SizedPath {
                    path: path.clone(),
                    bytes: size,
                    is_file: true,
                });
            }
            if qualifies {
                self.insert_largest(SizedPath {
                    path,
                    bytes: size,
                    is_file: true,
                });
            }
        }
    }

    /// Records a directory whose contents could not be listed.
    pub fn add_unreadable(&mut self, path: PathBuf) {
        self.unreadable_count += 1;
        if self.unreadable.len() < UNREADABLE_SAMPLE {
            self.unreadable.push(path);
        }
    }

    /// Absorbs a fully summarized child directory.
    pub fn add_dir(&mut self, path: PathBuf, mut child: DirSummary) {
        let kind = classify_dir(&path, self.markers, child.markers);
        if let Some(entries) = &mut self.entries {
            entries.push(SizedPath {
                path: path.clone(),
                bytes: child.bytes,
                is_file: false,
            });
        }
        self.dirs += 1;
        match kind {
            // Junk nested inside junk is folded into the outermost one.
            Some(kind) => {
                self.junk.push(JunkCandidate {
                    path,
                    kind,
                    bytes: child.bytes,
                });
                child.languages = Default::default();
            }
            None => self.junk.append(&mut child.junk),
        }
        self.absorb(child);
    }

    /// Combines two partial summaries of the same directory (see [`DirSummary::sibling`]).
    pub fn merge(mut self, mut other: DirSummary) -> DirSummary {
        self.junk.append(&mut other.junk);
        if let (Some(a), Some(b)) = (&mut self.entries, other.entries.take()) {
            a.extend(b);
        }
        self.markers.insert(other.markers);
        self.top_files = self.top_files.max(other.top_files);
        self.absorb(other);
        self
    }

    fn absorb(&mut self, child: DirSummary) {
        self.unreadable_count += child.unreadable_count;
        let room = UNREADABLE_SAMPLE.saturating_sub(self.unreadable.len());
        self.unreadable
            .extend(child.unreadable.into_iter().take(room));
        self.bytes += child.bytes;
        self.files += child.files;
        self.dirs += child.dirs;
        for (a, b) in self.categories.iter_mut().zip(child.categories) {
            tally(a, b.0, b.1);
        }
        for (a, b) in self.languages.iter_mut().zip(child.languages) {
            tally(a, b.0, b.1);
        }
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
        let mut categories: Vec<CategoryStat> = FileCategory::ALL
            .iter()
            .zip(self.categories)
            .filter(|(_, (_, files))| *files > 0)
            .map(|(&category, (bytes, files))| CategoryStat {
                category,
                bytes,
                files,
            })
            .collect();
        categories.sort_by_key(|c| std::cmp::Reverse(c.bytes));
        let mut languages: Vec<LanguageStat> = Language::ALL
            .iter()
            .zip(self.languages)
            .filter(|(_, (_, files))| *files > 0)
            .map(|(&language, (bytes, files))| LanguageStat {
                language,
                bytes,
                files,
            })
            .collect();
        languages.sort_by_key(|l| std::cmp::Reverse(l.files));
        ScanReport {
            root,
            total_bytes: self.bytes,
            file_count: self.files,
            dir_count: self.dirs,
            children,
            largest_files,
            junk,
            categories,
            languages,
            unreadable: self.unreadable,
            unreadable_count: self.unreadable_count,
        }
    }
}

fn tally(t: &mut Tally, bytes: u64, files: u64) {
    t.0 += bytes;
    t.1 += files;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::services::junk::JunkKind;

    /// Folds an in-memory tree like a real scanner would: files first, then subdirectories.
    /// Each node is (name, file size or None for a dir, children).
    struct Node(&'static str, Option<u64>, Vec<Node>);

    fn fold(dir: &Path, kids: &[Node], top: usize, root: bool) -> DirSummary {
        let mut s = if root {
            DirSummary::root(top)
        } else {
            DirSummary::new(top)
        };
        for Node(name, size, _) in kids {
            if let Some(size) = size {
                let path = dir.join(name);
                s.add_file(name, *size, || path);
            }
        }
        for Node(name, size, sub) in kids {
            if size.is_none() {
                let path = dir.join(name);
                let child = fold(&path, sub, top, false);
                s.add_dir(path, child);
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
        let children: Vec<(&Path, u64)> = r
            .children
            .iter()
            .map(|c| (c.path.as_path(), c.bytes))
            .collect();
        assert_eq!(
            children,
            [
                (Path::new("/r/app"), 501),
                (Path::new("/r/web"), 50),
                (Path::new("/r/notes"), 7),
                (Path::new("/r/readme.md"), 2)
            ]
        );
        let top: Vec<u64> = r.largest_files.iter().map(|f| f.bytes).collect();
        assert_eq!(top, [500, 30]);
        // Nested node_modules folds into the outer one; `notes/target` has no Cargo.toml.
        let junk: Vec<(&Path, JunkKind, u64)> = r
            .junk
            .iter()
            .map(|j| (j.path.as_path(), j.kind, j.bytes))
            .collect();
        assert_eq!(
            junk,
            [
                (Path::new("/r/app/target"), JunkKind::RustTarget, 500),
                (Path::new("/r/web/node_modules"), JunkKind::NodeModules, 50),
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
    fn categories_and_languages_skip_dependency_code() {
        let r = report(
            &[
                d(
                    "src",
                    vec![f("main.rs", 10), f("lib.rs", 5), f("logo.png", 40)],
                ),
                d("node_modules", vec![f("a.js", 100), f("b.js", 100)]),
            ],
            5,
        );
        let langs: Vec<(Language, u64)> =
            r.languages.iter().map(|l| (l.language, l.files)).collect();
        assert_eq!(langs, [(Language::Rust, 2)]);
        let code = r
            .categories
            .iter()
            .find(|c| c.category == FileCategory::Code)
            .unwrap();
        // File types still count everything on disk, dependencies included.
        assert_eq!((code.bytes, code.files), (215, 4));
        assert_eq!(r.categories[0].category, FileCategory::Code);
    }

    #[test]
    fn unreadable_folders_propagate_to_the_root() {
        let mut child = DirSummary::new(5);
        child.add_unreadable("/r/a/.Trash".into());
        let mut root = DirSummary::root(5);
        root.add_dir("/r/a".into(), child);
        let r = root.into_report("/r".into());
        assert_eq!(r.unreadable_count, 1);
        assert_eq!(r.unreadable, [PathBuf::from("/r/a/.Trash")]);
    }

    #[test]
    fn merge_of_sibling_partials_matches_sequential() {
        let mut a = DirSummary::new(2);
        a.add_file("a", 5, || "/r/a".into());
        a.add_file("b", 1, || "/r/b".into());
        let mut b = DirSummary::new(2);
        b.add_file("c", 9, || "/r/c".into());
        let m = a.merge(b);
        assert_eq!((m.bytes, m.files), (15, 3));
        let top: Vec<u64> = m.largest.iter().map(|f| f.bytes).collect();
        assert_eq!(top, [9, 5]);
    }
}
