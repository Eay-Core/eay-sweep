use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

/// One copy inside a [`DuplicateGroup`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateFile {
    pub path: PathBuf,
    pub modified_unix: i64,
}

/// Files with byte-identical contents (same size and full BLAKE3 hash).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub size: u64,
    pub files: Vec<DuplicateFile>,
}

impl DuplicateGroup {
    /// Bytes freed by keeping a single copy.
    pub fn wasted(&self) -> u64 {
        self.size * self.files.len().saturating_sub(1) as u64
    }
}

/// Result of a duplicate search under `root`; groups are ordered by wasted bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub root: PathBuf,
    pub groups: Vec<DuplicateGroup>,
    /// Files at or above the size threshold that were compared.
    pub files_compared: u64,
    pub min_size: u64,
}

impl DuplicateReport {
    pub fn wasted_bytes(&self) -> u64 {
        self.groups.iter().map(DuplicateGroup::wasted).sum()
    }

    /// The report after `removed` files are gone: groups left with one copy disappear.
    pub fn without(&self, removed: &HashSet<PathBuf>) -> Self {
        let groups = self
            .groups
            .iter()
            .map(|g| DuplicateGroup {
                size: g.size,
                files: g
                    .files
                    .iter()
                    .filter(|f| !removed.contains(&f.path))
                    .cloned()
                    .collect(),
            })
            .filter(|g| g.files.len() > 1)
            .collect();
        Self {
            groups,
            ..self.clone()
        }
    }
}

/// Which copy Smart Select keeps in every group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepRule {
    Oldest,
    Newest,
}

/// Every copy except the one `rule` keeps (ties go to the shorter path), across all groups.
pub fn smart_select(groups: &[DuplicateGroup], rule: KeepRule) -> Vec<PathBuf> {
    groups
        .iter()
        .flat_map(|g| {
            let keep = g.files.iter().min_by_key(|f| {
                let age = match rule {
                    KeepRule::Oldest => f.modified_unix,
                    KeepRule::Newest => -f.modified_unix,
                };
                (age, f.path.as_os_str().len())
            });
            let keep = keep.map(|f| &f.path);
            g.files
                .iter()
                .filter(move |f| Some(&f.path) != keep)
                .map(|f| f.path.clone())
        })
        .collect()
}

/// True when removing `selected` still leaves at least one copy in every group.
pub fn keeps_a_copy(groups: &[DuplicateGroup], selected: &HashSet<PathBuf>) -> bool {
    groups
        .iter()
        .all(|g| g.files.iter().any(|f| !selected.contains(&f.path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(size: u64, files: &[(&str, i64)]) -> DuplicateGroup {
        DuplicateGroup {
            size,
            files: files
                .iter()
                .map(|&(p, m)| DuplicateFile {
                    path: PathBuf::from(p),
                    modified_unix: m,
                })
                .collect(),
        }
    }

    #[test]
    fn smart_select_keeps_one_copy_per_group() {
        let groups = [
            group(10, &[("/a/x", 5), ("/b/x", 1), ("/c/x", 9)]),
            group(4, &[("/long/y", 3), ("/y", 3)]),
        ];
        let oldest = smart_select(&groups, KeepRule::Oldest);
        assert_eq!(oldest, ["/a/x", "/c/x", "/long/y"].map(PathBuf::from));
        let newest = smart_select(&groups, KeepRule::Newest);
        assert_eq!(newest, ["/a/x", "/b/x", "/long/y"].map(PathBuf::from));
        let set: HashSet<PathBuf> = newest.into_iter().collect();
        assert!(keeps_a_copy(&groups, &set));
        assert_eq!(groups[0].wasted(), 20);
    }

    #[test]
    fn removing_every_copy_is_detected_and_pruned() {
        let groups = vec![group(10, &[("/a", 1), ("/b", 2)])];
        let all: HashSet<PathBuf> = ["/a", "/b"].map(PathBuf::from).into();
        assert!(!keeps_a_copy(&groups, &all));
        let r = DuplicateReport {
            groups,
            ..Default::default()
        };
        let one: HashSet<PathBuf> = [PathBuf::from("/a")].into();
        assert!(r.without(&one).groups.is_empty());
    }
}
