//! Binary on-disk form of a [`FileIndex`], streamed so saving and loading need no second copy.
//!
//! Layout: magic, root length + UTF-8 root, truncated flag, build time, node count, names
//! length, nodes, names, BLAKE3 of everything before it. All numbers are little-endian.

use crate::fs_util::write_atomic_with;
use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use sweep_domain::entities::file_index::{FileIndex, IndexNode};

const MAGIC: &[u8; 8] = b"SWPIDX02";
const NODE_BYTES: u64 = 31;

/// Saves `index`. A root that is not valid Unicode is not saved.
pub fn save_index(path: &Path, index: &FileIndex) -> io::Result<()> {
    let Some(root) = index.root().to_str() else {
        return Err(io::Error::other("root path is not valid Unicode"));
    };
    write_atomic_with(path, |file| {
        let mut w = Hashed::new(file);
        w.write_all(MAGIC)?;
        w.write_all(&(root.len() as u32).to_le_bytes())?;
        w.write_all(root.as_bytes())?;
        w.write_all(&[u8::from(index.truncated())])?;
        w.write_all(&index.built_unix().to_le_bytes())?;
        w.write_all(&(index.nodes().len() as u64).to_le_bytes())?;
        w.write_all(&(index.names().len() as u64).to_le_bytes())?;
        for n in index.nodes() {
            w.write_all(&n.size.to_le_bytes())?;
            for v in [n.modified, n.name_start, n.parent, n.end, n.child_count] {
                w.write_all(&v.to_le_bytes())?;
            }
            w.write_all(&n.name_len.to_le_bytes())?;
            w.write_all(&[u8::from(n.is_dir)])?;
        }
        w.write_all(index.names().as_bytes())?;
        let digest = w.hash.finalize();
        w.inner.write_all(digest.as_bytes())
    })
}

/// Loads the saved index if it covers `target`. A missing, old or damaged file is `None`.
pub fn load_index(path: &Path, target: &Path) -> Option<FileIndex> {
    let file = File::open(path).ok()?;
    let file_len = file.metadata().ok()?.len();
    let mut r = Hashed::new(BufReader::with_capacity(1 << 16, file));
    if &r.array::<8>()? != MAGIC {
        return None;
    }
    let root_len = u64::from(u32::from_le_bytes(r.array()?));
    let root = PathBuf::from(r.text(root_len, file_len)?);
    if !target.starts_with(&root) {
        return None;
    }
    let truncated = r.array::<1>()?[0] != 0;
    let built_unix = i64::from_le_bytes(r.array()?);
    let node_count = u64::from_le_bytes(r.array()?);
    let names_len = u64::from_le_bytes(r.array()?);
    // Never reserve more than the file can hold.
    if node_count.checked_mul(NODE_BYTES)? > file_len {
        return None;
    }
    let mut nodes = Vec::with_capacity(node_count as usize);
    for _ in 0..node_count {
        let size = u64::from_le_bytes(r.array()?);
        let mut v = [0u32; 5];
        for x in &mut v {
            *x = u32::from_le_bytes(r.array()?);
        }
        let [modified, name_start, parent, end, child_count] = v;
        nodes.push(IndexNode {
            size,
            modified,
            name_start,
            parent,
            end,
            child_count,
            name_len: u16::from_le_bytes(r.array()?),
            is_dir: r.array::<1>()?[0] != 0,
        });
    }
    let names = r.text(names_len, file_len)?;
    let digest = r.hash.finalize();
    let mut stored = [0u8; 32];
    r.inner.read_exact(&mut stored).ok()?;
    if digest != stored {
        return None;
    }
    FileIndex::from_parts(root, nodes, names, truncated, built_unix)
}

/// Hashes everything that passes through.
struct Hashed<T> {
    inner: T,
    hash: blake3::Hasher,
}

impl<T> Hashed<T> {
    fn new(inner: T) -> Self {
        Self {
            inner,
            hash: blake3::Hasher::new(),
        }
    }
}

impl<W: Write> Write for Hashed<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<R: Read> Hashed<R> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let mut buf = [0u8; N];
        self.inner.read_exact(&mut buf).ok()?;
        self.hash.update(&buf);
        Some(buf)
    }

    fn text(&mut self, len: u64, max: u64) -> Option<String> {
        if len > max {
            return None;
        }
        let mut buf = vec![0u8; usize::try_from(len).ok()?];
        self.inner.read_exact(&mut buf).ok()?;
        self.hash.update(&buf);
        String::from_utf8(buf).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::entities::file_index::IndexBuilder;

    #[test]
    fn round_trips_and_rejects_damage() {
        let dir = std::env::temp_dir().join(format!("sweep-idx-{}", uuid::Uuid::new_v4()));
        let file = dir.join("file_index.bin");
        let root = dir.join("root");
        let mut b = IndexBuilder::new(root.clone(), 100);
        b.begin_dir(Some("é-dir"), 5);
        b.push_file(Some("a.txt"), 42, 1_700_000_000);
        b.end_dir();
        let index = b.finish();
        save_index(&file, &index).unwrap();

        assert_eq!(load_index(&file, &root.join("é-dir")), Some(index));
        assert!(load_index(&file, &dir).is_none(), "does not cover a parent");
        assert!(load_index(&dir.join("missing"), &root).is_none());

        let good = std::fs::read(&file).unwrap();
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x41;
            std::fs::write(&file, &bad).unwrap();
            assert!(load_index(&file, &root).is_none(), "flipped byte {at}");
            std::fs::write(&file, &good[..at]).unwrap();
            assert!(load_index(&file, &root).is_none(), "cut at {at}");
        }
        std::fs::write(&file, br#"{"root":"/x","entries":[]}"#).unwrap();
        assert!(load_index(&file, &root).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
