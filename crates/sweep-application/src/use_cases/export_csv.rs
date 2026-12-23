//! CSV exports (RFC 4180) that spreadsheets open as they are: UTF-8 with a byte order mark.

use std::fmt::Write;
use std::path::Path;
use sweep_domain::entities::duplicates::DuplicateReport;

/// One listed file; `modified_unix` is `None` when it is not known.
pub struct FileRow<'a> {
    pub path: &'a Path,
    pub bytes: u64,
    pub modified_unix: Option<i64>,
}

pub fn files_csv<'a>(rows: impl IntoIterator<Item = FileRow<'a>>) -> String {
    let mut out = String::from("\u{feff}Path,Size (bytes),Modified (UTC)\r\n");
    for r in rows {
        let _ = write!(
            out,
            "{},{},{}\r\n",
            path_cell(r.path),
            r.bytes,
            r.modified_unix.map(date).unwrap_or_default()
        );
    }
    out
}

/// One line per copy; copies of the same file share a group number.
pub fn duplicates_csv(report: &DuplicateReport) -> String {
    let mut out = String::from("\u{feff}Group,Path,Size (bytes),Modified (UTC)\r\n");
    for (i, group) in report.groups.iter().enumerate() {
        for f in &group.files {
            let _ = write!(
                out,
                "{},{},{},{}\r\n",
                i + 1,
                path_cell(&f.path),
                group.size,
                date(f.modified_unix)
            );
        }
    }
    out
}

fn path_cell(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.into_owned()
    }
}

fn date(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0)
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sweep_domain::entities::duplicates::{DuplicateFile, DuplicateGroup};

    #[test]
    fn quotes_awkward_names_and_keeps_unicode() {
        let csv = files_csv([
            FileRow {
                path: Path::new("/d/plain ünï.txt"),
                bytes: 5,
                modified_unix: Some(0),
            },
            FileRow {
                path: Path::new("/d/a, \"b\"\nc.txt"),
                bytes: 7,
                modified_unix: None,
            },
        ]);
        assert_eq!(
            csv,
            "\u{feff}Path,Size (bytes),Modified (UTC)\r\n\
             /d/plain ünï.txt,5,1970-01-01 00:00:00\r\n\
             \"/d/a, \"\"b\"\"\nc.txt\",7,\r\n"
        );
    }

    #[test]
    fn copies_share_a_group_number() {
        let file = |p: &str| DuplicateFile {
            path: p.into(),
            modified_unix: 0,
        };
        let group = |size, names: &[&str]| DuplicateGroup {
            size,
            files: names.iter().map(|n| file(n)).collect(),
        };
        let report = DuplicateReport {
            root: "/d".into(),
            groups: vec![group(9, &["/d/a", "/d/b"]), group(4, &["/d/c", "/d/e"])],
            files_compared: 4,
            min_size: 1,
        };
        let csv = duplicates_csv(&report);
        let groups: Vec<&str> = csv
            .lines()
            .skip(1)
            .map(|l| l.split(',').next().unwrap())
            .collect();
        assert_eq!(groups, ["1", "1", "2", "2"]);
    }
}
