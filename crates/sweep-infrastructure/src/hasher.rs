use std::fs::File;
use std::io::Read;
use std::path::Path;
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
}
