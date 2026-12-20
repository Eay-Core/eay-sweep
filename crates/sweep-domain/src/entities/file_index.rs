use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// One indexed file or directory entry kept in memory for instant search and browsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub path: PathBuf,
    pub name: String,
    pub name_lower: String,
    pub parent: PathBuf,
    pub ext: String,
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
        let name_lower = name.to_lowercase();
        let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let ext = if is_dir {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        };
        Self {
            path,
            name,
            name_lower,
            parent,
            ext,
            size,
            modified_unix,
            is_dir,
            child_count,
        }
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
        if self.dirs_only && !entry.is_dir {
            return false;
        }
        if self.files_only && entry.is_dir {
            return false;
        }
        if let Some(ext) = &self.ext
            && entry.ext != *ext
        {
            return false;
        }
        if let Some(min) = self.min_size
            && entry.size < min
        {
            return false;
        }
        if let Some(max) = self.max_size
            && entry.size > max
        {
            return false;
        }
        if !self.terms.is_empty() {
            let path_lower = entry.path.to_string_lossy().to_lowercase();
            for term in &self.terms {
                if !entry.name_lower.contains(term) && !path_lower.contains(term) {
                    return false;
                }
            }
        }
        true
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

/// In-memory index of one scanned root tree.
/// Entries are stored largest-first so top-N search results return instantly.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileIndex {
    pub root: PathBuf,
    pub root_size: u64,
    pub entries: Vec<IndexEntry>,
    pub truncated: bool,
}

impl FileIndex {
    pub fn new(
        root: PathBuf,
        root_size: u64,
        mut entries: Vec<IndexEntry>,
        truncated: bool,
    ) -> Self {
        entries.sort_by_key(|e| std::cmp::Reverse(e.size));
        Self {
            root,
            root_size,
            entries,
            truncated,
        }
    }

    /// Searches the entire index, prioritizing filename matches before path-only matches,
    /// keeping largest items first within each tier.
    pub fn search(&self, raw_query: &str, limit: usize) -> Vec<&IndexEntry> {
        let q = SearchQuery::parse(raw_query);
        if q.is_empty() {
            return self.entries.iter().take(limit).collect();
        }
        let mut name_hits = Vec::new();
        let mut path_hits = Vec::new();
        for e in &self.entries {
            if !q.matches(e) {
                continue;
            }
            if q.terms.is_empty() || q.terms.iter().all(|t| e.name_lower.contains(t)) {
                name_hits.push(e);
                if name_hits.len() >= limit {
                    break;
                }
            } else if path_hits.len() < limit {
                path_hits.push(e);
            }
        }
        if name_hits.len() < limit {
            let need = limit - name_hits.len();
            name_hits.extend(path_hits.into_iter().take(need));
        }
        name_hits
    }

    /// Searches only files (for the Largest files page integration).
    pub fn search_files(&self, raw_query: &str, limit: usize) -> Vec<&IndexEntry> {
        let mut q = SearchQuery::parse(raw_query);
        q.files_only = true;
        q.dirs_only = false;
        let mut hits = Vec::new();
        for e in &self.entries {
            if q.matches(e) {
                hits.push(e);
                if hits.len() >= limit {
                    break;
                }
            }
        }
        hits
    }

    /// Direct children of `dir`, sorted by `sort`.
    pub fn children_of(&self, dir: &Path, sort: ExplorerSort) -> Vec<&IndexEntry> {
        let mut out: Vec<&IndexEntry> = self.entries.iter().filter(|e| e.parent == dir).collect();
        match sort {
            ExplorerSort::SizeDesc => out.sort_by_key(|e| std::cmp::Reverse(e.size)),
            ExplorerSort::NameAsc => out.sort_by(|a, b| a.name_lower.cmp(&b.name_lower)),
            ExplorerSort::ModifiedDesc => out.sort_by_key(|e| std::cmp::Reverse(e.modified_unix)),
        }
        out
    }

    /// Returns a new index with any trashed paths (and their descendants) removed.
    pub fn without_paths(&self, trashed: &HashSet<PathBuf>) -> Self {
        let entries = self
            .entries
            .iter()
            .filter(|e| {
                !trashed
                    .iter()
                    .any(|t| e.path == *t || e.path.starts_with(t))
            })
            .cloned()
            .collect();
        Self {
            root: self.root.clone(),
            root_size: self.root_size,
            entries,
            truncated: self.truncated,
        }
    }

    pub fn entry(&self, path: &Path) -> Option<&IndexEntry> {
        self.entries.iter().find(|e| e.path == path)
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

    #[test]
    fn search_prioritizes_name_hits_largest_first() {
        let entries = vec![
            IndexEntry::new(PathBuf::from("/root/alpha/report.pdf"), 500, 10, false, 0),
            IndexEntry::new(
                PathBuf::from("/root/docs/report_final.pdf"),
                2000,
                20,
                false,
                0,
            ),
            IndexEntry::new(PathBuf::from("/root/report/notes.txt"), 9999, 30, false, 0),
        ];
        let idx = FileIndex::new(PathBuf::from("/root"), 12499, entries, false);
        let hits = idx.search("report", 10);
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].name, "report_final.pdf");
        assert_eq!(hits[1].name, "report.pdf");
        assert_eq!(hits[2].name, "notes.txt");
    }

    #[test]
    fn children_of_filters_direct_children_and_sorts() {
        let entries = vec![
            IndexEntry::new(PathBuf::from("/r/a"), 100, 1, true, 1),
            IndexEntry::new(PathBuf::from("/r/b"), 300, 3, false, 0),
            IndexEntry::new(PathBuf::from("/r/a/nested"), 100, 2, false, 0),
        ];
        let idx = FileIndex::new(PathBuf::from("/r"), 400, entries, false);
        let by_size = idx.children_of(Path::new("/r"), ExplorerSort::SizeDesc);
        assert_eq!(by_size.len(), 2);
        assert_eq!(by_size[0].name, "b");
        let by_name = idx.children_of(Path::new("/r"), ExplorerSort::NameAsc);
        assert_eq!(by_name[0].name, "a");
    }
}
