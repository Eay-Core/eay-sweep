//! Compact in-memory file index: fixed-size nodes in pre-order plus one shared name buffer.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};

/// One file or folder read out of a [`FileIndex`]. Built on demand for the rows shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified_unix: i64,
    pub is_dir: bool,
    /// Number of direct children (0 for files).
    pub child_count: u32,
}

impl IndexEntry {
    pub fn new(
        path: PathBuf,
        size: u64,
        modified_unix: i64,
        is_dir: bool,
        child_count: u32,
    ) -> Self {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        Self {
            path,
            name,
            size,
            modified_unix,
            is_dir,
            child_count,
        }
    }
}

impl IndexEntry {
    /// The folder to open for this entry: itself, or the one a file is in.
    pub fn folder(&self) -> &Path {
        if self.is_dir {
            &self.path
        } else {
            self.path.parent().unwrap_or(&self.path)
        }
    }

    /// Short type label: the extension in capitals, `Folder` or `File`.
    pub fn kind_label(&self) -> String {
        if self.is_dir {
            return "Folder".into();
        }
        match self.path.extension() {
            Some(ext) => ext.to_string_lossy().to_uppercase(),
            None => "File".into(),
        }
    }
}

/// Lowercase extension of a lowercase file name, with the rules of [`Path::extension`].
fn ext_of(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => "",
    }
}

/// Parsed search query supporting free-text terms and lightweight filters:
/// - `ext:dmg` or `*.dmg`
/// - `>100mb`, `>1gb`, `>500kb`, `<10mb`
/// - `is:dir` / `is:file` (or `type:dir` / `type:file`)
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub terms: Vec<String>,
    pub ext: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub dirs_only: bool,
    pub files_only: bool,
}

impl SearchQuery {
    pub fn parse(raw: &str) -> Self {
        let mut q = Self::default();
        for token in raw.split_whitespace() {
            let low = token.to_lowercase();
            if let Some(ext) = low.strip_prefix("ext:") {
                let cleaned = ext.trim_start_matches('.').trim();
                if !cleaned.is_empty() {
                    q.ext = Some(cleaned.to_string());
                }
            } else if let Some(ext) = low.strip_prefix("*.") {
                let cleaned = ext.trim();
                if !cleaned.is_empty() {
                    q.ext = Some(cleaned.to_string());
                }
            } else if let Some(kind) = low
                .strip_prefix("is:")
                .or_else(|| low.strip_prefix("type:"))
            {
                match kind {
                    "dir" | "folder" | "directory" => {
                        q.dirs_only = true;
                        q.files_only = false;
                    }
                    "file" => {
                        q.files_only = true;
                        q.dirs_only = false;
                    }
                    _ => q.terms.push(low),
                }
            } else if let Some(rest) = low.strip_prefix('>') {
                if let Some(bytes) = parse_size(rest) {
                    q.min_size = Some(bytes);
                } else {
                    q.terms.push(low);
                }
            } else if let Some(rest) = low.strip_prefix('<') {
                if let Some(bytes) = parse_size(rest) {
                    q.max_size = Some(bytes);
                } else {
                    q.terms.push(low);
                }
            } else {
                q.terms.push(low);
            }
        }
        q
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.ext.is_none()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && !self.dirs_only
            && !self.files_only
    }

    pub fn matches(&self, entry: &IndexEntry) -> bool {
        let name = entry.name.to_lowercase();
        if !self.accepts(&name, entry.size, entry.is_dir) {
            return false;
        }
        if self.terms.iter().all(|t| name.contains(t)) {
            return true;
        }
        let path = entry.path.to_string_lossy().to_lowercase();
        self.terms.iter().all(|t| path.contains(t))
    }

    /// Every filter except the free-text terms.
    fn accepts(&self, name_lower: &str, size: u64, is_dir: bool) -> bool {
        !(self.dirs_only && !is_dir
            || self.files_only && is_dir
            || self.min_size.is_some_and(|min| size < min)
            || self.max_size.is_some_and(|max| size > max)
            || self
                .ext
                .as_ref()
                .is_some_and(|ext| is_dir || ext_of(name_lower) != ext))
    }
}

/// Parses human size tokens like `500kb`, `100mb`, `1.5gb`, `2048`.
fn parse_size(token: &str) -> Option<u64> {
    let t = token.trim().to_lowercase();
    let (num_str, mult) = if let Some(n) = t.strip_suffix("gb").or_else(|| t.strip_suffix('g')) {
        (n, 1_000_000_000.0)
    } else if let Some(n) = t.strip_suffix("mb").or_else(|| t.strip_suffix('m')) {
        (n, 1_000_000.0)
    } else if let Some(n) = t.strip_suffix("kb").or_else(|| t.strip_suffix('k')) {
        (n, 1_000.0)
    } else if let Some(n) = t.strip_suffix('b') {
        (n, 1.0)
    } else {
        (t.as_str(), 1.0)
    };
    let val: f64 = num_str.trim().parse().ok()?;
    if val < 0.0 || !val.is_finite() {
        return None;
    }
    Some((val * mult) as u64)
}

/// Sort order for the Storage Explorer listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExplorerSort {
    #[default]
    SizeDesc,
    NameAsc,
    ModifiedDesc,
}

impl ExplorerSort {
    pub const ALL: [Self; 3] = [Self::SizeDesc, Self::NameAsc, Self::ModifiedDesc];

    pub fn label(self) -> &'static str {
        match self {
            Self::SizeDesc => "Size",
            Self::NameAsc => "Name",
            Self::ModifiedDesc => "Modified",
        }
    }
}

/// Storage record of one entry. Entries are kept in pre-order: a folder is followed by its
/// whole subtree, which ends right before `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexNode {
    pub size: u64,
    pub modified: u32,
    pub name_start: u32,
    pub parent: u32,
    pub end: u32,
    pub child_count: u32,
    pub name_len: u16,
    pub is_dir: bool,
}

/// Index of one scanned root tree. Node 0 is the root itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileIndex {
    root: PathBuf,
    nodes: Vec<IndexNode>,
    names: String,
    truncated: bool,
    built_unix: i64,
}

/// Builds a [`FileIndex`] from a depth-first walk.
pub struct IndexBuilder {
    index: FileIndex,
    open: Vec<u32>,
    interned: HashMap<u64, (u32, u16)>,
    max_entries: usize,
}

impl IndexBuilder {
    pub fn new(root: PathBuf, max_entries: usize) -> Self {
        let node = IndexNode {
            size: 0,
            modified: 0,
            name_start: 0,
            parent: 0,
            end: 1,
            child_count: 0,
            name_len: 0,
            is_dir: true,
        };
        Self {
            index: FileIndex {
                root,
                nodes: vec![node],
                names: String::new(),
                truncated: false,
                built_unix: chrono::Utc::now().timestamp(),
            },
            open: vec![0],
            interned: HashMap::new(),
            max_entries,
        }
    }

    /// Adds a file to the open folder. `name` is `None` when it is not valid Unicode: such a
    /// file counts toward sizes but is not listed, because its path could not be rebuilt.
    pub fn push_file(&mut self, name: Option<&str>, size: u64, modified_unix: i64) {
        self.count_child(size);
        self.push(name, size, modified_unix, false);
    }

    /// Opens a folder and returns whether it is listed. Close it with [`Self::end_dir`], also
    /// when it is not listed; its contents then only count toward the sizes above it.
    pub fn begin_dir(&mut self, name: Option<&str>, modified_unix: i64) -> bool {
        self.count_child(0);
        let node = if self.hidden() {
            None
        } else {
            self.push(name, 0, modified_unix, true)
        };
        self.open.push(node.unwrap_or(u32::MAX));
        node.is_some()
    }

    pub fn end_dir(&mut self) {
        let end = self.index.nodes.len() as u32;
        if self.open.len() < 2 {
            return;
        }
        if let Some(node) = self
            .open
            .pop()
            .and_then(|i| self.index.nodes.get_mut(i as usize))
        {
            node.end = end;
        }
    }

    pub fn finish(mut self) -> FileIndex {
        while self.open.len() > 1 {
            self.end_dir();
        }
        self.index.nodes[0].end = self.index.nodes.len() as u32;
        self.index.nodes.shrink_to_fit();
        self.index.names.shrink_to_fit();
        self.index
    }

    /// Inside a folder that is not listed.
    fn hidden(&self) -> bool {
        self.open.last() == Some(&u32::MAX)
    }

    fn count_child(&mut self, size: u64) {
        if let Some(node) = self
            .open
            .last()
            .and_then(|&i| self.index.nodes.get_mut(i as usize))
        {
            node.child_count = node.child_count.saturating_add(1);
        }
        if size > 0 {
            for &i in &self.open {
                if let Some(node) = self.index.nodes.get_mut(i as usize) {
                    node.size = node.size.saturating_add(size);
                }
            }
        }
    }

    fn push(&mut self, name: Option<&str>, size: u64, modified: i64, is_dir: bool) -> Option<u32> {
        let name = name?;
        if self.hidden() {
            return None;
        }
        if self.index.len() >= self.max_entries {
            self.index.truncated = true;
            return None;
        }
        let (name_start, name_len) = self.intern(name)?;
        let id = self.index.nodes.len() as u32;
        self.index.nodes.push(IndexNode {
            size,
            modified: u32::try_from(modified.max(0)).unwrap_or(u32::MAX),
            name_start,
            parent: *self.open.last()?,
            end: id + 1,
            child_count: 0,
            name_len,
            is_dir,
        });
        Some(id)
    }

    /// Stores each distinct name once: trees repeat names like `index.js` thousands of times.
    fn intern(&mut self, name: &str) -> Option<(u32, u16)> {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        let key = hasher.finish();
        if let Some(&(start, len)) = self.interned.get(&key)
            && self.index.names[start as usize..start as usize + len as usize] == *name
        {
            return Some((start, len));
        }
        let start = u32::try_from(self.index.names.len()).ok()?;
        let len = u16::try_from(name.len()).ok()?;
        self.index.names.push_str(name);
        self.interned.insert(key, (start, len));
        Some((start, len))
    }
}

/// Keeps the `limit` largest items seen; the earlier one wins a tie.
struct Largest {
    limit: usize,
    heap: BinaryHeap<Reverse<(u64, Reverse<u32>)>>,
}

impl Largest {
    fn new(limit: usize) -> Self {
        Self {
            limit,
            heap: BinaryHeap::new(),
        }
    }

    fn push(&mut self, size: u64, id: u32) {
        self.heap.push(Reverse((size, Reverse(id))));
        if self.heap.len() > self.limit {
            self.heap.pop();
        }
    }

    fn merge(&mut self, other: Self) {
        for Reverse((size, Reverse(id))) in other.heap {
            self.push(size, id);
        }
    }

    fn into_ids(self) -> impl Iterator<Item = u32> {
        self.heap
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse((_, Reverse(id)))| id)
    }
}

impl FileIndex {
    /// Rebuilds an index from stored parts, or `None` when they do not form a valid tree.
    pub fn from_parts(
        root: PathBuf,
        nodes: Vec<IndexNode>,
        names: String,
        truncated: bool,
        built_unix: i64,
    ) -> Option<Self> {
        let first = nodes.first()?;
        if !first.is_dir || first.end as usize != nodes.len() {
            return None;
        }
        for (i, n) in nodes.iter().enumerate() {
            let start = n.name_start as usize;
            names.get(start..start + n.name_len as usize)?;
            if i > 0 {
                let parent = nodes[..i].get(n.parent as usize)?;
                let inside = n.end as usize > i && n.end <= parent.end;
                if !parent.is_dir || !inside || (!n.is_dir && n.end as usize != i + 1) {
                    return None;
                }
            }
        }
        Some(Self {
            root,
            nodes,
            names,
            truncated,
            built_unix,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Storage records; node 0 is the root.
    pub fn nodes(&self) -> &[IndexNode] {
        &self.nodes
    }

    /// The buffer every node name points into.
    pub fn names(&self) -> &str {
        &self.names
    }

    /// Listed entries, not counting the root.
    pub fn len(&self) -> usize {
        self.nodes.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn total_size(&self) -> u64 {
        self.nodes[0].size
    }

    /// True when the entry cap was reached. Folder sizes are still complete.
    pub fn truncated(&self) -> bool {
        self.truncated
    }

    pub fn built_unix(&self) -> i64 {
        self.built_unix
    }

    /// Heap memory held by this index.
    pub fn heap_bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<IndexNode>() + self.names.capacity()
    }

    fn name(&self, n: &IndexNode) -> &str {
        &self.names[n.name_start as usize..n.name_start as usize + n.name_len as usize]
    }

    fn path_of(&self, id: u32) -> PathBuf {
        let mut chain = Vec::new();
        let mut at = id;
        while at != 0 {
            chain.push(at);
            at = self.nodes[at as usize].parent;
        }
        let mut path = self.root.clone();
        for &i in chain.iter().rev() {
            path.push(self.name(&self.nodes[i as usize]));
        }
        path
    }

    fn read(&self, id: u32) -> IndexEntry {
        let n = &self.nodes[id as usize];
        IndexEntry::new(
            self.path_of(id),
            n.size,
            i64::from(n.modified),
            n.is_dir,
            n.child_count,
        )
    }

    /// Direct children of node `dir`, in walk order.
    fn child_ids(&self, dir: u32) -> impl Iterator<Item = u32> {
        let end = self.nodes[dir as usize].end;
        let mut next = dir + 1;
        std::iter::from_fn(move || {
            (next < end).then(|| {
                let id = next;
                next = self.nodes[id as usize].end;
                id
            })
        })
    }

    fn find(&self, path: &Path) -> Option<u32> {
        let mut at = 0;
        for part in path.strip_prefix(&self.root).ok()?.components() {
            let Component::Normal(part) = part else {
                return None;
            };
            let part = part.to_str()?;
            at = self
                .child_ids(at)
                .find(|&i| self.name(&self.nodes[i as usize]) == part)?;
        }
        Some(at)
    }

    /// Searches the entire index: names before path-only matches, largest first in each tier.
    pub fn search(&self, raw_query: &str, limit: usize) -> Vec<IndexEntry> {
        let (names, paths) = self.collect(&SearchQuery::parse(raw_query), limit);
        names
            .into_ids()
            .chain(paths.into_ids())
            .take(limit)
            .map(|id| self.read(id))
            .collect()
    }

    /// Files only, largest first whether the name or the path matched.
    pub fn search_files(&self, raw_query: &str, limit: usize) -> Vec<IndexEntry> {
        let mut q = SearchQuery::parse(raw_query);
        q.files_only = true;
        q.dirs_only = false;
        let (names, paths) = self.collect(&q, limit);
        let mut ids: Vec<u32> = names.into_ids().chain(paths.into_ids()).collect();
        ids.sort_by_key(|&i| (Reverse(self.nodes[i as usize].size), i));
        ids.truncate(limit);
        ids.into_iter().map(|id| self.read(id)).collect()
    }

    /// The largest entries matching by name, and those matching by path only. A big index is
    /// split over the processor cores, so typing stays smooth.
    fn collect(&self, q: &SearchQuery, limit: usize) -> (Largest, Largest) {
        const MIN_PART: usize = 50_000;
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let parts = (self.nodes.len() / MIN_PART).clamp(1, cores);
        let size = self.nodes.len().div_ceil(parts);
        let part = |i: usize| i * size..((i + 1) * size).min(self.nodes.len());
        std::thread::scope(|scope| {
            let others: Vec<_> = (1..parts)
                .map(|i| scope.spawn(move || self.collect_range(q, limit, part(i))))
                .collect();
            let (mut names, mut paths) = self.collect_range(q, limit, part(0));
            for other in others {
                let (n, p) = other.join().expect("search does not panic");
                names.merge(n);
                paths.merge(p);
            }
            (names, paths)
        })
    }

    /// One pass over the entries in `range`. A term found in a folder's path holds for
    /// everything below it, so each entry only checks its own name plus the seam with its
    /// parent's path.
    fn collect_range(
        &self,
        q: &SearchQuery,
        limit: usize,
        range: std::ops::Range<usize>,
    ) -> (Largest, Largest) {
        struct Open {
            end: u32,
            path_len: usize,
            hits: Vec<bool>,
        }
        let mut names = Largest::new(limit);
        let mut paths = Largest::new(limit);
        let sep = std::path::MAIN_SEPARATOR;
        let mut path = self.root.to_string_lossy().to_lowercase();
        let mut stack = vec![Open {
            end: self.nodes[0].end,
            path_len: path.len(),
            hits: q.terms.iter().map(|t| path.contains(t)).collect(),
        }];
        // Folders the range starts inside of, outermost first.
        let mut above = Vec::new();
        let mut id = self.nodes[range.start].parent;
        while range.start > 0 && id != 0 {
            above.push(id);
            id = self.nodes[id as usize].parent;
        }
        for &id in above.iter().rev() {
            let n = &self.nodes[id as usize];
            if !path.ends_with(sep) {
                path.push(sep);
            }
            path.push_str(&self.name(n).to_lowercase());
            stack.push(Open {
                end: n.end,
                path_len: path.len(),
                hits: q.terms.iter().map(|t| path.contains(t)).collect(),
            });
        }
        let mut lower = String::new();
        for i in range.start.max(1)..range.end {
            let n = &self.nodes[i];
            let id = i as u32;
            while stack.len() > 1 && stack.last().is_some_and(|o| o.end <= id) {
                stack.pop();
            }
            let Some(parent) = stack.last() else { break };
            path.truncate(parent.path_len);

            let name = self.name(n);
            lower.clear();
            if name.is_ascii() {
                lower.push_str(name);
                lower.make_ascii_lowercase();
            } else {
                lower.push_str(&name.to_lowercase());
            }
            let accepted = q.accepts(&lower, n.size, n.is_dir);
            if !accepted && !n.is_dir {
                continue;
            }
            if q.terms.is_empty() {
                if accepted {
                    names.push(n.size, id);
                }
                continue;
            }
            if !path.ends_with(sep) {
                path.push(sep);
            }
            path.push_str(&lower);
            let mut in_name = true;
            let mut hits = Vec::new();
            let mut all = true;
            for (t, term) in q.terms.iter().enumerate() {
                let own = lower.contains(term.as_str());
                in_name &= own;
                let hit = own || parent.hits[t] || {
                    let mut from = parent.path_len.saturating_sub(term.len());
                    while !path.is_char_boundary(from) {
                        from -= 1;
                    }
                    path[from..].contains(term.as_str())
                };
                all &= hit;
                if n.is_dir {
                    hits.push(hit);
                } else if !all {
                    break;
                }
            }
            if accepted && all {
                if in_name {
                    names.push(n.size, id);
                } else {
                    paths.push(n.size, id);
                }
            }
            if n.is_dir {
                stack.push(Open {
                    end: n.end,
                    path_len: path.len(),
                    hits,
                });
            }
        }
        (names, paths)
    }

    /// Direct children of `dir`, sorted by `sort`.
    pub fn children_of(&self, dir: &Path, sort: ExplorerSort) -> Vec<IndexEntry> {
        let Some(dir) = self.find(dir) else {
            return Vec::new();
        };
        let mut ids: Vec<u32> = self.child_ids(dir).collect();
        let node = |i: &u32| &self.nodes[*i as usize];
        match sort {
            ExplorerSort::SizeDesc => ids.sort_by_key(|i| Reverse(node(i).size)),
            ExplorerSort::NameAsc => ids.sort_by_cached_key(|i| self.name(node(i)).to_lowercase()),
            ExplorerSort::ModifiedDesc => ids.sort_by_key(|i| Reverse(node(i).modified)),
        }
        ids.into_iter().map(|id| self.read(id)).collect()
    }

    /// A copy without the trashed paths and everything in them; the folders above shrink.
    pub fn without_paths(&self, trashed: &HashSet<PathBuf>) -> Self {
        let mut gone: Vec<u32> = trashed
            .iter()
            .filter_map(|p| self.find(p))
            .filter(|&i| i != 0)
            .collect();
        gone.sort_unstable();
        let mut nodes = self.nodes.clone();
        let mut cuts: Vec<(u32, u32)> = Vec::new();
        for id in gone {
            if cuts.last().is_some_and(|&(_, end)| id < end) {
                continue; // inside a folder that is already going
            }
            let IndexNode {
                size, parent, end, ..
            } = nodes[id as usize];
            cuts.push((id, end));
            nodes[parent as usize].child_count =
                nodes[parent as usize].child_count.saturating_sub(1);
            let mut at = parent;
            loop {
                nodes[at as usize].size = nodes[at as usize].size.saturating_sub(size);
                if at == 0 {
                    break;
                }
                at = nodes[at as usize].parent;
            }
        }
        // Entries removed before position `i`; `i` itself is never inside a cut.
        let removed_before = |i: u32| -> u32 {
            cuts.iter()
                .take_while(|(start, _)| *start < i)
                .map(|(start, end)| end - start)
                .sum()
        };
        let mut kept =
            Vec::with_capacity(nodes.len() - removed_before(nodes.len() as u32) as usize);
        let mut cut = cuts.iter().peekable();
        for (i, mut n) in nodes.into_iter().enumerate() {
            let i = i as u32;
            while cut.peek().is_some_and(|(_, end)| *end <= i) {
                cut.next();
            }
            if cut.peek().is_some_and(|(start, _)| *start <= i) {
                continue;
            }
            n.parent -= removed_before(n.parent);
            n.end -= removed_before(n.end);
            kept.push(n);
        }
        Self {
            root: self.root.clone(),
            nodes: kept,
            names: self.names.clone(),
            truncated: self.truncated,
            built_unix: self.built_unix,
        }
    }

    pub fn entry(&self, path: &Path) -> Option<IndexEntry> {
        self.find(path).filter(|&i| i != 0).map(|id| self.read(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_query_tokens() {
        let q = SearchQuery::parse("invoice ext:dmg >100mb is:file");
        assert_eq!(q.terms, vec!["invoice"]);
        assert_eq!(q.ext.as_deref(), Some("dmg"));
        assert_eq!(q.min_size, Some(100_000_000));
        assert!(q.files_only);
        assert!(!q.dirs_only);
    }

    #[test]
    fn parse_wildcard_extension_and_max_size() {
        let q = SearchQuery::parse("*.rs <5kb");
        assert_eq!(q.ext.as_deref(), Some("rs"));
        assert_eq!(q.max_size, Some(5_000));
        assert!(q.terms.is_empty());
    }

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:\\r" } else { "/r" })
    }

    /// r/ { alpha/report.pdf 500, docs/{report_final.pdf 2000, Old/x.TXT 7}, report/notes.txt 9999 }
    fn sample() -> FileIndex {
        let mut b = IndexBuilder::new(root(), 100);
        b.begin_dir(Some("alpha"), 1);
        b.push_file(Some("report.pdf"), 500, 10);
        b.end_dir();
        b.begin_dir(Some("docs"), 2);
        b.push_file(Some("report_final.pdf"), 2000, 20);
        b.begin_dir(Some("Old"), 3);
        b.push_file(Some("x.TXT"), 7, 5);
        b.end_dir();
        b.end_dir();
        b.begin_dir(Some("report"), 4);
        b.push_file(Some("notes.txt"), 9999, 30);
        b.end_dir();
        b.finish()
    }

    fn names(hits: &[IndexEntry]) -> Vec<&str> {
        hits.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn splitting_a_search_finds_the_same_entries() {
        let idx = sample();
        let ids = |(n, p): (Largest, Largest)| {
            let ids = |l: Largest| l.into_ids().collect::<Vec<_>>();
            (ids(n), ids(p))
        };
        for query in [
            "report",
            "docs x",
            "docs\\old",
            "docs/old",
            "r",
            "is:dir",
            ">100b",
            "zz",
        ] {
            let q = SearchQuery::parse(query);
            let whole = ids(idx.collect_range(&q, 10, 0..idx.nodes.len()));
            for cut in 1..idx.nodes.len() {
                let (mut names, mut paths) = idx.collect_range(&q, 10, 0..cut);
                let (n, p) = idx.collect_range(&q, 10, cut..idx.nodes.len());
                names.merge(n);
                paths.merge(p);
                assert_eq!(ids((names, paths)), whole, "{query} cut at {cut}");
            }
        }
    }

    #[test]
    fn search_puts_name_hits_first_and_largest_first() {
        let idx = sample();
        assert_eq!(
            names(&idx.search("report", 10)),
            ["report", "report_final.pdf", "report.pdf", "notes.txt"]
        );
        assert_eq!(
            names(&idx.search("report", 2)),
            ["report", "report_final.pdf"]
        );
        assert_eq!(
            names(&idx.search_files("report", 10)),
            ["notes.txt", "report_final.pdf", "report.pdf"]
        );
        assert_eq!(names(&idx.search("ext:txt", 10)), ["notes.txt", "x.TXT"]);
        assert_eq!(names(&idx.search("is:dir <100", 10)), ["Old"]);
        assert_eq!(idx.search("", 1)[0].name, "report");
    }

    #[test]
    fn search_matches_across_path_separators() {
        let idx = sample();
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            names(&idx.search(&format!("docs{sep}old{sep}x"), 10)),
            ["x.TXT"]
        );
        // One term in a parent folder, the other in the name.
        assert_eq!(names(&idx.search("docs final", 10)), ["report_final.pdf"]);
        assert!(idx.search(&format!("alpha{sep}x"), 10).is_empty());
    }

    #[test]
    fn indexed_search_agrees_with_query_matches() {
        let idx = sample();
        let all = idx.search("", 100);
        assert_eq!(all.len(), idx.len());
        for q in [
            "r",
            "docs",
            "o x",
            "pdf >600",
            "*.pdf report",
            "é",
            "is:file t",
        ] {
            let query = SearchQuery::parse(q);
            let mut want: Vec<_> = all
                .iter()
                .filter(|e| query.matches(e))
                .map(|e| &e.path)
                .collect();
            let got = idx.search(q, 100);
            let mut got: Vec<_> = got.iter().map(|e| &e.path).collect();
            want.sort();
            got.sort();
            assert_eq!(got, want, "{q}");
        }
    }

    #[test]
    fn children_and_lookup_use_exact_paths() {
        let idx = sample();
        let by_size = idx.children_of(&root(), ExplorerSort::SizeDesc);
        assert_eq!(names(&by_size), ["report", "docs", "alpha"]);
        assert_eq!(by_size[1].size, 2007);
        assert_eq!(by_size[1].child_count, 2);
        let by_name = idx.children_of(&root(), ExplorerSort::NameAsc);
        assert_eq!(names(&by_name), ["alpha", "docs", "report"]);
        let file = root().join("docs").join("Old").join("x.TXT");
        assert_eq!(idx.entry(&file).unwrap().path, file);
        assert!(idx.entry(&root().join("docs").join("nope")).is_none());
        assert!(
            idx.children_of(Path::new("elsewhere"), ExplorerSort::NameAsc)
                .is_empty()
        );
        assert_eq!(idx.total_size(), 12_506);
    }

    #[test]
    fn trashing_shrinks_every_folder_above() {
        let docs = root().join("docs");
        let gone: HashSet<_> = [
            docs.join("Old"),
            docs.join("Old").join("x.TXT"),
            root().join("alpha").join("report.pdf"),
        ]
        .into();
        let idx = sample().without_paths(&gone);
        assert_eq!(idx.total_size(), 11_999);
        let docs = idx.entry(&docs).unwrap();
        assert_eq!((docs.size, docs.child_count), (2000, 1));
        assert_eq!(idx.entry(&root().join("alpha")).unwrap().child_count, 0);
        assert_eq!(names(&idx.search("txt", 10)), ["notes.txt"]);
        // Still a valid tree, so it can be stored.
        let again = FileIndex::from_parts(
            idx.root().into(),
            idx.nodes().to_vec(),
            idx.names().into(),
            idx.truncated(),
            idx.built_unix(),
        );
        assert_eq!(again, Some(idx));
    }

    #[test]
    fn cap_and_unreadable_names_keep_sizes_complete() {
        let mut b = IndexBuilder::new(root(), 2);
        b.begin_dir(None, 0); // not valid Unicode
        b.push_file(Some("inside"), 5, 0);
        b.begin_dir(Some("deeper"), 0);
        b.push_file(Some("too"), 5, 0);
        b.end_dir();
        b.end_dir();
        b.begin_dir(Some("d"), 0);
        b.push_file(Some("one"), 10, 0);
        b.push_file(Some("two"), 20, 0);
        b.end_dir();
        let idx = b.finish();
        assert!(idx.truncated());
        assert_eq!(idx.len(), 2);
        assert_eq!(idx.total_size(), 40);
        let d = idx.entry(&root().join("d")).unwrap();
        assert_eq!((d.size, d.child_count), (30, 2));
        assert!(idx.search("inside", 10).is_empty());
    }

    #[test]
    fn repeated_names_are_stored_once() {
        let mut b = IndexBuilder::new(root(), 100);
        for d in ["a", "b", "c"] {
            b.begin_dir(Some(d), 0);
            b.push_file(Some("package.json"), 1, 0);
            b.end_dir();
        }
        assert_eq!(b.finish().names(), "apackage.jsonbc");
    }

    #[test]
    fn broken_parts_are_rejected() {
        let good = sample();
        let build = |f: &dyn Fn(&mut Vec<IndexNode>)| {
            let mut nodes = good.nodes().to_vec();
            f(&mut nodes);
            FileIndex::from_parts(root(), nodes, good.names().into(), false, 0)
        };
        assert!(build(&|_| {}).is_some());
        assert!(build(&|n| n.clear()).is_none());
        assert!(build(&|n| n[2].parent = 2).is_none());
        assert!(build(&|n| n[1].end = 1).is_none());
        assert!(build(&|n| n[2].end = 9).is_none());
        assert!(build(&|n| n[3].name_start = u32::MAX).is_none());
        assert!(build(&|n| n.truncate(4)).is_none());
    }
}
