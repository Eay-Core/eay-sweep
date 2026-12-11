use crate::ports::{AppError, ContentHasherPort, FileScannerPort, ScannedFile};
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::Hash;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use sweep_domain::entities::duplicates::{DuplicateFile, DuplicateGroup, DuplicateReport};

/// Stage 2 hashes only this many leading bytes.
pub const PARTIAL_BYTES: u64 = 8 * 1024;
pub const STAGE_LIST: u8 = 0;
pub const STAGE_PARTIAL: u8 = 1;
pub const STAGE_FULL: u8 = 2;

/// Live progress of a search, shared with the UI. `done` / `total` count files hashed in
/// the current hashing stage. Set `cancel` to stop.
#[derive(Default)]
pub struct DupProgress {
    pub stage: AtomicU8,
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: Arc<AtomicBool>,
}

/// Three-stage duplicate finder: same size, then same first [`PARTIAL_BYTES`], then same
/// full BLAKE3 hash. Each stage only hashes files that still have a twin.
pub struct FindDuplicatesUseCase {
    scanner: Arc<dyn FileScannerPort>,
    hasher: Arc<dyn ContentHasherPort>,
}

impl FindDuplicatesUseCase {
    pub fn new(scanner: Arc<dyn FileScannerPort>, hasher: Arc<dyn ContentHasherPort>) -> Self {
        Self { scanner, hasher }
    }

    /// Blocking; hashes in parallel. Files that vanish or can't be read are skipped.
    pub fn find(
        &self,
        root: &Path,
        min_size: u64,
        p: &DupProgress,
    ) -> Result<DuplicateReport, AppError> {
        p.stage.store(STAGE_LIST, Ordering::Relaxed);
        let files = self.scanner.list_files(root, min_size)?;
        let files_compared = files.len() as u64;
        let by_size = split(files.into_iter().map(|f| (f.size, f)));
        let by_partial = self.refine(by_size, Some(PARTIAL_BYTES), STAGE_PARTIAL, p)?;
        // The partial hash already covered small files completely.
        let (mut same, big): (Vec<_>, Vec<_>) = by_partial
            .into_iter()
            .partition(|g| g[0].size <= PARTIAL_BYTES);
        same.extend(self.refine(big, None, STAGE_FULL, p)?);

        let mut groups: Vec<DuplicateGroup> = same
            .into_iter()
            .map(|g| {
                let mut files: Vec<DuplicateFile> = g
                    .iter()
                    .map(|f| DuplicateFile {
                        path: f.path.clone(),
                        modified_unix: f.modified_unix,
                    })
                    .collect();
                files.sort_by(|a, b| a.path.cmp(&b.path));
                DuplicateGroup {
                    size: g[0].size,
                    files,
                }
            })
            .collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.wasted()));
        Ok(DuplicateReport {
            root: root.to_path_buf(),
            groups,
            files_compared,
            min_size,
        })
    }

    /// Splits every group by content hash (of the first `limit` bytes), dropping singles.
    fn refine(
        &self,
        groups: Vec<Vec<ScannedFile>>,
        limit: Option<u64>,
        stage: u8,
        p: &DupProgress,
    ) -> Result<Vec<Vec<ScannedFile>>, AppError> {
        let files: Vec<(usize, ScannedFile)> = groups
            .into_iter()
            .enumerate()
            .flat_map(|(i, g)| g.into_iter().map(move |f| (i, f)))
            .collect();
        p.stage.store(stage, Ordering::Relaxed);
        p.done.store(0, Ordering::Relaxed);
        p.total.store(files.len() as u64, Ordering::Relaxed);
        let hashed: Vec<((usize, [u8; 32]), ScannedFile)> = files
            .into_par_iter()
            .filter_map(|(i, f)| {
                if p.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let hash = self.hasher.hash(&f.path, limit).ok();
                p.done.fetch_add(1, Ordering::Relaxed);
                Some(((i, hash?), f))
            })
            .collect();
        if p.cancel.load(Ordering::Relaxed) {
            return Err(AppError::Io("search cancelled".into()));
        }
        Ok(split(hashed))
    }
}

/// Groups by key, keeping only groups with at least two members.
fn split<K: Hash + Eq>(items: impl IntoIterator<Item = (K, ScannedFile)>) -> Vec<Vec<ScannedFile>> {
    let mut map: HashMap<K, Vec<ScannedFile>> = HashMap::new();
    for (k, f) in items {
        map.entry(k).or_default().push(f);
    }
    map.into_values().filter(|g| g.len() > 1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::use_cases::analyze_disk::DirSummary;
    use async_trait::async_trait;
    use std::path::PathBuf;

    /// Files are `(path, contents)`; hashes are the (truncated) contents themselves.
    struct Fake(Vec<(&'static str, Vec<u8>)>);

    #[async_trait]
    impl FileScannerPort for Fake {
        async fn scan_directory(&self, _: &Path) -> Result<Vec<ScannedFile>, AppError> {
            unimplemented!()
        }
        fn summarize_directory(&self, _: &Path, _: usize) -> Result<DirSummary, AppError> {
            unimplemented!()
        }
        fn list_files(&self, _: &Path, min: u64) -> Result<Vec<ScannedFile>, AppError> {
            Ok(self
                .0
                .iter()
                .filter(|(_, c)| c.len() as u64 >= min)
                .map(|(p, c)| ScannedFile {
                    path: PathBuf::from(p),
                    size: c.len() as u64,
                    modified_unix: 0,
                    is_dir: false,
                })
                .collect())
        }
    }

    impl ContentHasherPort for Fake {
        fn hash(&self, path: &Path, limit: Option<u64>) -> Result<[u8; 32], AppError> {
            let (_, c) = self.0.iter().find(|(p, _)| Path::new(p) == path).unwrap();
            let n = limit.map_or(c.len(), |l| (l as usize).min(c.len()));
            let mut h = [0u8; 32];
            // Cheap stand-in for a real hash: sum and last byte of the hashed prefix.
            h[..8].copy_from_slice(&c[..n].iter().map(|&b| b as u64).sum::<u64>().to_le_bytes());
            h[8] = c[n - 1];
            Ok(h)
        }
    }

    #[test]
    fn finds_only_byte_identical_files() {
        let big = |last: u8| {
            let mut v = vec![7u8; PARTIAL_BYTES as usize + 10];
            *v.last_mut().unwrap() = last;
            v
        };
        let fake = Arc::new(Fake(vec![
            ("/a", big(1)),
            ("/b", big(1)),
            ("/c", big(2)),       // same size and first 8 KB, differs at the end
            ("/d", vec![7u8; 5]), // small twin of /e
            ("/e", vec![7u8; 5]),
            ("/f", vec![7u8; 6]), // unique size
            ("/g", vec![1u8; 2]), // below min size
            ("/h", vec![1u8; 2]),
        ]));
        let uc = FindDuplicatesUseCase::new(fake.clone(), fake);
        let r = uc.find(Path::new("/"), 3, &DupProgress::default()).unwrap();
        let paths: Vec<Vec<&str>> = r
            .groups
            .iter()
            .map(|g| g.files.iter().map(|f| f.path.to_str().unwrap()).collect())
            .collect();
        assert_eq!(paths, [vec!["/a", "/b"], vec!["/d", "/e"]]);
        assert_eq!(r.files_compared, 6);
        assert_eq!(r.wasted_bytes(), PARTIAL_BYTES + 10 + 5);
    }
}
