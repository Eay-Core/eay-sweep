//! The biggest folders inside one that is being scanned, while their sizes grow.

use super::{Job, Worker, lock};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

/// Folders shown by name; the rest count as "Other".
pub const SHOWN: usize = 5;

/// Sizes read so far.
#[derive(Debug, Clone, Default)]
pub struct LiveSizes {
    pub total: u64,
    /// At most [`SHOWN`] folders. Each keeps its place while it is shown.
    pub folders: Vec<(PathBuf, u64)>,
}

/// Fills `shown` with the biggest of `sizes`, which is sorted by size. A folder keeps its place
/// until another one that is not shown has `margin` percent of its size.
pub(super) fn keep_places(shown: &mut Vec<PathBuf>, sizes: &[(PathBuf, u64)], margin: u64) {
    let size = |p: &Path| sizes.iter().find(|(q, _)| q == p).map_or(0, |(_, b)| *b);
    for (path, bytes) in sizes.iter().take(SHOWN).filter(|(_, b)| *b > 0) {
        if shown.contains(path) {
            continue;
        }
        if shown.len() < SHOWN {
            shown.push(path.clone());
        } else if let Some(least) = shown.iter_mut().min_by_key(|p| size(p))
            && *bytes * 100 > size(least) * margin
        {
            *least = path.clone();
        }
    }
}

impl Worker {
    /// How the folders in `root` grow in the scan that is running.
    pub fn live_sizes(&self, root: &Path) -> LiveSizes {
        let mut s = lock(&self.shared);
        let Some(Job::Scanning { scanner, shown, .. }) = s.jobs.get_mut(root) else {
            return LiveSizes::default();
        };
        let mut sizes: Vec<(PathBuf, u64)> = lock(&scanner.sizes)
            .iter()
            .map(|(path, bytes)| (path.clone(), bytes.load(Ordering::Relaxed)))
            .collect();
        let total = sizes.iter().map(|(_, b)| b).sum();
        // The files next to the folders.
        sizes.retain(|(path, _)| path != root);
        sizes.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
        keep_places(shown, &sizes, 110);
        let folders = shown
            .iter()
            .filter_map(|p| sizes.iter().find(|(q, _)| q == p).cloned())
            .collect();
        LiveSizes { total, folders }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_keep_their_place_until_a_clearly_bigger_one_comes() {
        let sizes = |list: &[(&str, u64)]| -> Vec<(PathBuf, u64)> {
            let mut v: Vec<_> = list.iter().map(|(p, b)| (PathBuf::from(p), *b)).collect();
            v.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
            v
        };
        let mut shown = Vec::new();
        keep_places(&mut shown, &sizes(&[("a", 1), ("b", 2), ("empty", 0)]), 110);
        assert_eq!(shown, ["b", "a"].map(PathBuf::from));
        // Growing past another one changes no place.
        let five = [("a", 90), ("b", 50), ("c", 40), ("d", 30), ("e", 100)];
        keep_places(&mut shown, &sizes(&five), 110);
        assert_eq!(shown, ["b", "a", "e", "c", "d"].map(PathBuf::from));
        let close = [
            ("a", 90),
            ("b", 50),
            ("c", 40),
            ("d", 100),
            ("e", 100),
            ("f", 42),
        ];
        keep_places(&mut shown, &sizes(&close), 110);
        assert_eq!(shown, ["b", "a", "e", "c", "d"].map(PathBuf::from));
        // At the end the five biggest count.
        keep_places(&mut shown, &sizes(&close), 100);
        assert_eq!(shown, ["b", "a", "e", "f", "d"].map(PathBuf::from));
    }
}
