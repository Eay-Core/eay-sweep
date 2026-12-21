use std::io;
use std::path::Path;

/// Writes `bytes` to `path` via a temp file and rename, so a crash never leaves a
/// half-written file. Creates the parent folder if needed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_creates_dirs_and_replaces() {
        let dir = std::env::temp_dir().join(format!("sweep-atomic-{}", std::process::id()));
        let p = dir.join("sub/x.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        let back = std::fs::read(&p).unwrap();
        let leftovers = std::fs::read_dir(p.parent().unwrap()).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back, b"two");
        assert_eq!(leftovers, 1);
    }
}
