//! Smart File Filter: big files narrowed down by size, age and type, e.g. installers in
//! Downloads nobody has touched for a year.

use crate::ports::ScannedFile;
use sweep_domain::services::file_kind::{FileCategory, categorize};

/// Smaller files are never listed: they are not where the space goes.
pub const MIN_SIZE: u64 = 10 * 1024 * 1024;
/// At most this many matches are shown, largest first.
pub const MAX_MATCHES: usize = 500;

const DAY: i64 = 86_400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeFilter {
    #[default]
    Any,
    Over100Mb,
    Over1Gb,
}

impl SizeFilter {
    pub const ALL: [SizeFilter; 3] = [Self::Any, Self::Over100Mb, Self::Over1Gb];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any size",
            Self::Over100Mb => "≥ 100 MB",
            Self::Over1Gb => "≥ 1 GB",
        }
    }

    fn min_bytes(self) -> u64 {
        match self {
            Self::Any => 0,
            Self::Over100Mb => 100 * 1024 * 1024,
            Self::Over1Gb => 1024 * 1024 * 1024,
        }
    }
}

/// Age by last modification: access times are often not recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgeFilter {
    #[default]
    Any,
    Over6Months,
    Over1Year,
}

impl AgeFilter {
    pub const ALL: [AgeFilter; 3] = [Self::Any, Self::Over6Months, Self::Over1Year];

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "Any age",
            Self::Over6Months => "Untouched 6+ months",
            Self::Over1Year => "Untouched 1+ year",
        }
    }

    fn min_age_secs(self) -> i64 {
        match self {
            Self::Any => 0,
            Self::Over6Months => 182 * DAY,
            Self::Over1Year => 365 * DAY,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileFilter {
    pub size: SizeFilter,
    pub age: AgeFilter,
    /// `None` matches every type.
    pub category: Option<FileCategory>,
}

impl FileFilter {
    pub fn is_active(&self) -> bool {
        *self != Self::default()
    }

    pub fn matches(&self, f: &ScannedFile, now_unix: i64) -> bool {
        f.size >= self.size.min_bytes()
            && now_unix - f.modified_unix >= self.age.min_age_secs()
            && self.category.is_none_or(|c| {
                f.path
                    .file_name()
                    .is_some_and(|n| categorize(&n.to_string_lossy()).0 == c)
            })
    }

    /// Matches in `files` order (callers pass them largest first), at most [`MAX_MATCHES`].
    pub fn apply<'a>(&self, files: &'a [ScannedFile], now_unix: i64) -> Vec<&'a ScannedFile> {
        files
            .iter()
            .filter(|f| self.matches(f, now_unix))
            .take(MAX_MATCHES)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const NOW: i64 = 1_800_000_000;
    const MB: u64 = 1024 * 1024;

    fn file(name: &str, mb: u64, days_old: i64) -> ScannedFile {
        ScannedFile {
            path: PathBuf::from("/d").join(name),
            size: mb * MB,
            modified_unix: NOW - days_old * DAY,
            is_dir: false,
        }
    }

    #[test]
    fn narrows_by_size_age_and_type() {
        let files = [
            file("movie.mkv", 2048, 10),
            file("Setup.DMG", 600, 400),
            file("backup.zip", 150, 200),
            file("notes.pdf", 20, 800),
        ];
        let names = |f: FileFilter| -> Vec<String> {
            f.apply(&files, NOW)
                .iter()
                .map(|f| f.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert!(!FileFilter::default().is_active());
        assert_eq!(names(FileFilter::default()).len(), 4);
        let big = FileFilter {
            size: SizeFilter::Over1Gb,
            ..Default::default()
        };
        assert_eq!(names(big), ["movie.mkv"]);
        let stale = FileFilter {
            age: AgeFilter::Over6Months,
            ..Default::default()
        };
        assert_eq!(names(stale), ["Setup.DMG", "backup.zip", "notes.pdf"]);
        let old_installers = FileFilter {
            size: SizeFilter::Over100Mb,
            age: AgeFilter::Over1Year,
            category: Some(FileCategory::DiskImages),
        };
        assert!(old_installers.is_active());
        assert_eq!(names(old_installers), ["Setup.DMG"]);
    }
}
