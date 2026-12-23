use crate::fs_util::write_atomic_with;
use serde::{Deserialize, Serialize, Serializer};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use sweep_application::ports::{AppError, ContentHasherPort};

/// BLAKE3 over a file's contents (streamed, so large files never sit in memory).
#[derive(Default, Clone, Copy)]
pub struct Blake3Hasher;

impl ContentHasherPort for Blake3Hasher {
    fn hash(&self, path: &Path, limit: Option<u64>) -> Result<[u8; 32], AppError> {
        let io = |e: std::io::Error| AppError::Io(format!("{}: {e}", path.display()));
        let file = File::open(path).map_err(io)?;
        let mut h = blake3::Hasher::new();
        match limit {
            Some(n) => h.update_reader(file.take(n)),
            None => h.update_reader(file),
        }
        .map_err(io)?;
        Ok(*h.finalize().as_bytes())
    }
}

/// One remembered hash as stored on disk.
#[derive(Serialize, Deserialize, Clone)]
struct CacheEntry {
    path: PathBuf,
    limit: Option<u64>,
    size: u64,
    mtime_ns: u64,
    hash: String,
}

type CacheKey = (PathBuf, Option<u64>);

/// A file counts as unchanged while its size and mtime match.
#[derive(Clone, Copy)]
struct Known {
    size: u64,
    mtime_ns: u64,
    hash: [u8; 32],
}

/// [`Blake3Hasher`] that remembers hashes in a JSON file, so rescanning the same
/// folder for duplicates only reads files that changed. Share one per process.
pub struct CachedHasher {
    path: Option<PathBuf>,
    entries: Mutex<HashMap<CacheKey, Known>>,
}

impl CachedHasher {
    /// Loads the cache from `path`; a missing or corrupt file starts empty.
    pub fn load(path: Option<PathBuf>) -> Self {
        let entries = path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Vec<CacheEntry>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| {
                let hash = *blake3::Hash::from_hex(&e.hash).ok()?.as_bytes();
                let known = Known {
                    size: e.size,
                    mtime_ns: e.mtime_ns,
                    hash,
                };
                Some(((e.path, e.limit), known))
            })
            .collect();
        Self {
            path,
            entries: Mutex::new(entries),
        }
    }

    /// Writes the cache, dropping entries for files that are gone or changed.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|(path, _), e| stamp(path) == Some((e.size, e.mtime_ns)));
        write_atomic_with(path, |w| {
            let mut json = serde_json::Serializer::new(w);
            json.collect_seq(entries.iter().map(|((path, limit), e)| CacheEntry {
                path: path.clone(),
                limit: *limit,
                size: e.size,
                mtime_ns: e.mtime_ns,
                hash: blake3::Hash::from_bytes(e.hash).to_hex().to_string(),
            }))
            .map_err(std::io::Error::other)
        })
    }
}

/// `(size, mtime in ns)`, or `None` if the file can't be read.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    let ns = m
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos() as u64;
    Some((m.len(), ns))
}

impl ContentHasherPort for CachedHasher {
    fn hash(&self, path: &Path, limit: Option<u64>) -> Result<[u8; 32], AppError> {
        let Some((size, mtime_ns)) = stamp(path) else {
            return Blake3Hasher.hash(path, limit);
        };
        let key = (path.to_path_buf(), limit);
        let lock = || self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = lock().get(&key)
            && (e.size, e.mtime_ns) == (size, mtime_ns)
        {
            return Ok(e.hash);
        }
        // Hash outside the lock so rayon threads don't serialize on it.
        let hash = Blake3Hasher.hash(path, limit)?;
        let known = Known {
            size,
            mtime_ns,
            hash,
        };
        lock().insert(key, known);
        Ok(hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_hash_only_reads_the_prefix() {
        let dir = std::env::temp_dir().join(format!("sweep-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::write(&a, b"same-prefix-1").unwrap();
        std::fs::write(&b, b"same-prefix-2").unwrap();
        let h = Blake3Hasher;
        let partial = (h.hash(&a, Some(11)).unwrap(), h.hash(&b, Some(11)).unwrap());
        let full = (h.hash(&a, None).unwrap(), h.hash(&b, None).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(partial.0, partial.1);
        assert_ne!(full.0, full.1);
    }

    #[test]
    fn cache_survives_reload_and_notices_changes() {
        let dir = std::env::temp_dir().join(format!("sweep-hcache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (f, cache) = (dir.join("f"), dir.join("cache.json"));
        std::fs::write(&f, b"v1").unwrap();
        let h = CachedHasher::load(Some(cache.clone()));
        let first = h.hash(&f, None).unwrap();
        h.save().unwrap();

        // Reloaded cache answers without reading the file: poison the cached value to prove it.
        let mut text = std::fs::read_to_string(&cache).unwrap();
        let real = blake3::Hash::from_bytes(first).to_hex().to_string();
        text = text.replace(&real, &"0".repeat(64));
        std::fs::write(&cache, text).unwrap();
        let h2 = CachedHasher::load(Some(cache.clone()));
        let cached = h2.hash(&f, None).unwrap();

        // A changed size invalidates the entry.
        std::fs::write(&f, b"v2-longer").unwrap();
        let fresh = h2.hash(&f, None).unwrap();
        let expected = Blake3Hasher.hash(&f, None).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(cached, [0u8; 32]);
        assert_eq!(fresh, expected);
    }
}
