//! Search and folder listings the pages show. Results are kept until their inputs change:
//! an index can hold millions of files and every frame asks for the same list.

use crate::*;
use std::cell::RefCell;
use std::rc::Rc;
use sweep_domain::entities::file_index::SearchQuery;

/// The last result and what it was made from.
type Memo<K, V> = RefCell<Option<(K, Rc<Vec<V>>)>>;

#[derive(Default)]
pub struct Queries {
    palette: Memo<(u64, String), IndexEntry>,
    explorer: Memo<(u64, PathBuf, String, ExplorerSort), IndexEntry>,
    files: Memo<FilesKey, ScannedFile>,
}

#[derive(PartialEq)]
struct FilesKey {
    source: FilesSource,
    query: String,
    filter: FileFilter,
    sort: ExplorerSort,
    /// Age filters move on with the clock.
    hour: i64,
}

enum FilesSource {
    /// Version of the file index.
    Index(u64),
    Listing(Arc<Vec<ScannedFile>>),
}

impl PartialEq for FilesSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Index(a), Self::Index(b)) => a == b,
            (Self::Listing(a), Self::Listing(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

fn memo<K: PartialEq, V>(slot: &Memo<K, V>, key: K, make: impl FnOnce() -> Vec<V>) -> Rc<Vec<V>> {
    if let Some((k, value)) = &*slot.borrow()
        && *k == key
    {
        return value.clone();
    }
    let value = Rc::new(make());
    *slot.borrow_mut() = Some((key, value.clone()));
    value
}

impl SweepApp {
    /// The Largest files page shows a filtered list instead of the scan's top files.
    pub(crate) fn files_filtered(&self) -> bool {
        self.file_filter.is_active() || !self.files_query.trim().is_empty()
    }

    /// The folder whose index the Explorer shows: the open one, unless it went elsewhere.
    pub(crate) fn explorer_root(&self) -> &Path {
        if self.explorer_dir.starts_with(&self.root) {
            &self.root
        } else {
            &self.explorer_dir
        }
    }

    /// The folder whose index the current page or the palette searches, if any.
    fn index_target(&self) -> Option<PathBuf> {
        if self.page == PAGE_EXPLORER {
            return Some(self.explorer_root().to_path_buf());
        }
        let needed =
            self.palette_open || (self.page == PAGE_FILES && !self.files_query.trim().is_empty());
        needed.then(|| self.root.clone())
    }

    /// Loads or builds the file index when something on screen needs it, and lets the worker
    /// free it when nothing does.
    pub(crate) fn sync_index(&mut self) {
        let target = self.index_target();
        self.worker.set_index_in_use(target.is_some());
        let Some(target) = target else {
            self.queries.palette.take();
            self.queries.explorer.take();
            return;
        };
        if !matches!(self.worker.index_state(&target), IndexState::Idle) {
            return;
        }
        // Outside the Explorer the search can wait: two walks of the same disk slow each other.
        let scanning = matches!(
            self.worker.state(&target),
            RootState::Scanning { .. }
                | RootState::Ready {
                    rescanning: Some(_),
                    ..
                }
        );
        if self.page == PAGE_EXPLORER || !scanning {
            self.worker.index_folder(target, false);
        }
    }

    /// Files matching the filter, in the chosen order; empty until the listing is ready.
    /// The flag is true when they come from the file index: with a search text and an index,
    /// files of any size are found, not only the big ones.
    pub(crate) fn file_matches_with_source(&self) -> (Rc<Vec<ScannedFile>>, bool) {
        let now = chrono::Utc::now().timestamp();
        let query = self.files_query.trim();
        let index = (!query.is_empty())
            .then(|| self.worker.index_covering(&self.root))
            .flatten();
        let source = match (&index, self.worker.files_state(&self.root)) {
            (Some(_), _) => FilesSource::Index(self.worker.index_version()),
            (None, FilesState::Ready(files)) => FilesSource::Listing(files),
            _ => return (Rc::default(), false),
        };
        let listing = match &source {
            FilesSource::Listing(files) => Some(files.clone()),
            FilesSource::Index(_) => None,
        };
        let key = FilesKey {
            source,
            query: query.to_string(),
            filter: self.file_filter,
            sort: self.files_sort,
            hour: now / 3600,
        };
        let from_index = index.is_some();
        let files = memo(&self.queries.files, key, || {
            let candidates: Vec<ScannedFile> = match (&index, &listing) {
                (Some(index), _) => index
                    .search_files(query, 500)
                    .into_iter()
                    .filter(|e| e.path.starts_with(&self.root))
                    .map(|e| ScannedFile {
                        path: e.path,
                        size: e.size,
                        modified_unix: e.modified_unix,
                        is_dir: false,
                    })
                    .collect(),
                (None, Some(files)) if query.is_empty() => {
                    return self.sorted(self.file_filter.apply(files, now));
                }
                (None, Some(files)) => {
                    let q = SearchQuery::parse(query);
                    let entry = |f: &ScannedFile| {
                        IndexEntry::new(f.path.clone(), f.size, f.modified_unix, false, 0)
                    };
                    files
                        .iter()
                        .filter(|f| q.matches(&entry(f)))
                        .cloned()
                        .collect()
                }
                (None, None) => Vec::new(),
            };
            self.sorted(self.file_filter.apply(&candidates, now))
        });
        (files, from_index)
    }

    fn sorted(&self, files: Vec<&ScannedFile>) -> Vec<ScannedFile> {
        let mut out: Vec<ScannedFile> = files.into_iter().cloned().collect();
        match self.files_sort {
            ExplorerSort::SizeDesc => out.sort_by_key(|f| std::cmp::Reverse(f.size)),
            ExplorerSort::NameAsc => out.sort_by_cached_key(|f| {
                f.path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_lowercase())
            }),
            ExplorerSort::ModifiedDesc => {
                out.sort_by_key(|f| std::cmp::Reverse(f.modified_unix));
            }
        }
        out
    }

    pub(crate) fn file_matches(&self) -> Rc<Vec<ScannedFile>> {
        self.file_matches_with_source().0
    }

    pub(crate) fn palette_file_hits(&self) -> Rc<Vec<IndexEntry>> {
        let q = self.palette_query.trim();
        let Some(index) = self.worker.index_covering(&self.root) else {
            return Rc::default();
        };
        if q.is_empty() {
            return Rc::default();
        }
        let key = (self.worker.index_version(), q.to_string());
        memo(&self.queries.palette, key, || index.search(q, 15))
    }

    pub(crate) fn explorer_entries(&self) -> Rc<Vec<IndexEntry>> {
        let Some(index) = self.worker.index_covering(&self.explorer_dir) else {
            return Rc::default();
        };
        let q = self.explorer_query.trim();
        let key = (
            self.worker.index_version(),
            self.explorer_dir.clone(),
            q.to_string(),
            self.explorer_sort,
        );
        memo(&self.queries.explorer, key, || {
            if q.is_empty() {
                index.children_of(&self.explorer_dir, self.explorer_sort)
            } else {
                index.search(q, 500)
            }
        })
    }

    pub(crate) fn explorer_selected_entry(&self) -> Option<IndexEntry> {
        let target = self.explorer_selected.as_ref()?;
        self.worker
            .index_covering(&self.explorer_dir)?
            .entry(target)
    }
}
