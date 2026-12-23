use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Folders the user never wants scanned or cleaned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Exclusions {
    folders: Vec<PathBuf>,
}

impl Exclusions {
    pub fn new(folders: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut out = Self::default();
        for f in folders {
            out.add(f);
        }
        out
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// Adds a folder. False when it is already covered or has no parent (a whole drive).
    pub fn add(&mut self, folder: PathBuf) -> bool {
        if folder.parent().is_none() || self.contains(&folder) {
            return false;
        }
        self.folders.push(folder);
        true
    }

    pub fn remove(&mut self, index: usize) -> Option<PathBuf> {
        (index < self.folders.len()).then(|| self.folders.remove(index))
    }

    /// `path` is an excluded folder or sits inside one: do not scan it.
    pub fn contains(&self, path: &Path) -> bool {
        self.any(|excluded| is_inside(&key(path), excluded))
    }

    /// Cleaning `path` would touch an excluded folder: it is inside one, or holds one.
    pub fn blocks(&self, path: &Path) -> bool {
        self.any(|excluded| {
            let path = key(path);
            is_inside(&path, excluded) || is_inside(excluded, &path)
        })
    }

    fn any(&self, test: impl Fn(&[String]) -> bool) -> bool {
        self.folders.iter().any(|f| test(&key(f)))
    }
}

fn is_inside(path: &[String], folder: &[String]) -> bool {
    path.starts_with(folder)
}

/// Comparable path parts: `.` and `..` resolved, the Windows `\\?\` prefix dropped, and lower
/// case where file systems ignore case.
fn key(path: &Path) -> Vec<String> {
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            other => {
                let text = other.as_os_str().to_string_lossy();
                if cfg!(any(windows, target_os = "macos")) {
                    let low = text.to_lowercase();
                    let low = low
                        .strip_prefix(r"\\?\unc\")
                        .map(|share| format!(r"\\{share}"))
                        .unwrap_or_else(|| low.trim_start_matches(r"\\?\").to_string());
                    parts.push(low);
                } else {
                    parts.push(text.into_owned());
                }
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf {
        PathBuf::from(if cfg!(windows) {
            format!("C:{}", s.replace('/', "\\"))
        } else {
            s.to_string()
        })
    }

    #[test]
    fn covers_the_folder_and_its_contents_only() {
        let ex = Exclusions::new([p("/w/keep")]);
        assert!(ex.contains(&p("/w/keep")));
        assert!(ex.contains(&p("/w/keep/a/b")));
        assert!(!ex.contains(&p("/w/keeper")));
        assert!(!ex.contains(&p("/w")));
    }

    #[test]
    fn cleaning_a_parent_is_blocked_too() {
        let ex = Exclusions::new([p("/w/target/keep")]);
        assert!(ex.blocks(&p("/w/target")));
        assert!(ex.blocks(&p("/w/target/keep/x")));
        assert!(ex.blocks(&p("/w/other/../target")));
        assert!(!ex.blocks(&p("/w/target/other")));
        assert!(!Exclusions::default().blocks(&p("/w")));
    }

    #[test]
    fn add_ignores_drives_and_covered_folders() {
        let mut ex = Exclusions::default();
        assert!(!ex.add(p("/")));
        assert!(ex.add(p("/w/a")));
        assert!(!ex.add(p("/w/a/b")));
        assert_eq!(ex.remove(3), None);
        assert_eq!(ex.remove(0), Some(p("/w/a")));
        assert!(ex.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn windows_spellings_match() {
        let ex = Exclusions::new([PathBuf::from(r"C:\Work\Keep")]);
        for s in [r"c:\work\KEEP\x", "C:/Work/Keep", r"\\?\C:\Work\Keep"] {
            assert!(ex.contains(Path::new(s)), "{s}");
        }
    }
}
