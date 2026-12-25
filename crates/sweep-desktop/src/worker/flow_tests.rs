//! The index, saved scans and exclusions working together on a real folder.

use super::*;
use std::time::Duration;
use sweep_domain::entities::file_index::ExplorerSort;

struct Fixture {
    dir: PathBuf,
    root: PathBuf,
}

impl Fixture {
    /// `root/{big,small}/f.bin` of 3,000 and 10 bytes.
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("sweep-worker-{}", uuid::Uuid::new_v4()));
        let root = dir.join("root");
        for (name, size) in [("big", 3000), ("small", 10)] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("f.bin"), vec![1u8; size]).unwrap();
        }
        Self { dir, root }
    }

    /// A worker as a fresh start of the app would make it.
    fn worker(&self) -> Worker {
        let w = Worker::default();
        w.init_exclusions(Some(self.dir.join("exclusions.json")));
        w.init_saved_scans(Some(self.dir.join("scans")));
        w.init_index_cache(Some(self.dir.join("file_index.bin")));
        w
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn wait(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out: {what}");
}

fn idle(w: &Worker) {
    wait("jobs to end", || w.wake.active.load(Ordering::Relaxed) == 0);
}

fn names(w: &Worker, root: &Path) -> Vec<String> {
    let index = w.index_covering(root).expect("index in memory");
    index
        .children_of(root, ExplorerSort::NameAsc)
        .into_iter()
        .map(|e| e.name)
        .collect()
}

#[test]
fn index_is_freed_when_unused_and_read_back_from_disk() {
    let f = Fixture::new();
    std::fs::write(f.dir.join("file_index.json"), b"old").unwrap();
    let w = f.worker();
    w.index_folder(f.root.clone(), false);
    idle(&w);
    assert_eq!(names(&w, &f.root), ["big", "small"]);
    assert!(!f.dir.join("file_index.json").exists(), "old cache removed");

    let long_ago = Instant::now().checked_sub(Duration::from_secs(61)).unwrap();
    w.set_index_in_use(true);
    lock(&w.shared).index.last_used = Some(long_ago);
    w.release_unused_index();
    assert!(w.index_covering(&f.root).is_some(), "still on screen");
    w.set_index_in_use(false);
    w.release_unused_index();
    assert!(w.index_covering(&f.root).is_some(), "only just left");
    lock(&w.shared).index.last_used = Some(long_ago);
    w.release_unused_index();
    assert!(w.index_covering(&f.root).is_none(), "freed");

    // Not on disk any more, but still in the saved index: proof that no walk happened.
    std::fs::remove_dir_all(f.root.join("small")).unwrap();
    w.index_folder(f.root.clone(), false);
    idle(&w);
    assert_eq!(names(&w, &f.root), ["big", "small"]);
    w.index_folder(f.root.clone(), true);
    idle(&w);
    assert_eq!(names(&w, &f.root), ["big"]);
}

#[test]
fn removed_files_leave_the_saved_index_even_when_it_is_not_loaded() {
    let f = Fixture::new();
    let w = f.worker();
    w.index_folder(f.root.clone(), false);
    w.scan(f.root.clone());
    idle(&w);

    let next = f.worker();
    next.files_removed(&HashSet::from([f.root.join("big")]));
    assert!(next.index_covering(&f.root).is_none(), "not kept in memory");
    next.index_folder(f.root.clone(), false);
    idle(&next);
    assert_eq!(names(&next, &f.root), ["small"]);
    assert_eq!(next.show_saved_report(&f.root), Some(false), "needs a scan");
}

#[test]
fn saved_report_is_shown_without_a_scan() {
    let f = Fixture::new();
    let first = f.worker();
    first.show_saved(f.root.clone());
    idle(&first);
    assert!(!first.has_result(&f.root), "never scanned: stays empty");
    first.open(f.root.clone());
    idle(&first);
    let RootState::Ready { report, .. } = first.state(&f.root) else {
        panic!("scanned");
    };
    let total = report.total_bytes;

    std::fs::remove_dir_all(f.root.join("small")).unwrap();
    let next = f.worker();
    next.open(f.root.clone());
    idle(&next);
    let RootState::Ready { report, .. } = next.state(&f.root) else {
        panic!("shown");
    };
    assert_eq!(report.total_bytes, total, "recent: not scanned again");
    assert_eq!(report.children.len(), 2);
}

#[test]
fn a_big_folder_opens_from_the_scan_above_it() {
    let f = Fixture::new();
    let big = f.root.join("big");
    for i in 0..sweep_infrastructure::scanner::SUBFOLDER_MIN_ENTRIES {
        std::fs::write(big.join(format!("{i}.rs")), b"x").unwrap();
    }
    let w = f.worker();
    w.scan(f.root.clone());
    idle(&w);

    // Gone from the disk after the scan: only the kept report still knows it.
    std::fs::remove_file(big.join("0.rs")).unwrap();
    let files = |w: &Worker| {
        w.open(big.clone());
        idle(w);
        let RootState::Ready { report, .. } = w.state(&big) else {
            panic!("shown");
        };
        assert_eq!(report.children.len() as u64, report.file_count);
        report.file_count
    };
    let all = sweep_infrastructure::scanner::SUBFOLDER_MIN_ENTRIES + 1;
    assert_eq!(files(&w), all, "not scanned again");
    assert!(w.last_run(&big).is_none());
    assert_eq!(files(&f.worker()), all, "nor after a restart");

    let next = f.worker();
    next.files_removed(&HashSet::from([big.join("0.rs")]));
    assert_eq!(files(&next), all - 1, "changed: scanned again");
}

#[test]
fn changing_exclusions_drops_old_results_and_scans_again() {
    let f = Fixture::new();
    let w = f.worker();
    w.index_folder(f.root.clone(), false);
    w.scan(f.root.clone());
    idle(&w);
    w.set_exclusions(Exclusions::new([f.root.join("big")]), &f.root);
    assert!(w.index_covering(&f.root).is_none());
    idle(&w);
    let RootState::Ready { report, .. } = w.state(&f.root) else {
        panic!("scanned again");
    };
    assert!(report.children.iter().all(|c| c.path != f.root.join("big")));
    w.index_folder(f.root.clone(), false);
    idle(&w);
    assert_eq!(names(&w, &f.root), ["small"]);
    // The list survives a restart, and cleaning refuses it.
    let next = f.worker();
    assert!(next.exclusions().contains(&f.root.join("big/f.bin")));
}

#[test]
fn a_damaged_exclusion_list_is_reported_and_kept() {
    let f = Fixture::new();
    let file = f.dir.join("exclusions.json");
    std::fs::write(&file, b"[oops").unwrap();
    let w = f.worker();
    assert_eq!(w.take_notices().len(), 1);
    w.set_exclusions(Exclusions::new([f.root.join("big")]), &f.root);
    idle(&w);
    let aside = std::fs::read(f.dir.join("exclusions.damaged.json")).unwrap();
    assert_eq!(aside, b"[oops");
    assert!(f.worker().take_notices().is_empty());
}

#[test]
#[cfg(unix)]
fn a_folder_that_opens_now_makes_the_saved_report_old() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let lock_big = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(f.root.join("big"), mode).unwrap();
    };
    lock_big(0o000);
    let w = f.worker();
    w.scan(f.root.clone());
    idle(&w);
    let still_locked = f.worker().show_saved_report(&f.root);
    lock_big(0o755);
    assert_eq!(still_locked, Some(true), "a new scan would find the same");
    assert_eq!(f.worker().show_saved_report(&f.root), Some(false));
}
