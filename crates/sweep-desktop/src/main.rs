//! eay-sweep desktop app: scan a folder, see where the space went, trash regenerable junk.
// No console window behind the app in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod view;
mod worker;

use eayui_core::app::{EayApp, run_app};
use eayui_core::{ActionId, EayTheme, NodeId, UiArena};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sweep_application::ports::ScannedFile;
use sweep_application::use_cases::clean_junk::TrashItem;
use sweep_application::use_cases::filter_files::{AgeFilter, FileFilter, SizeFilter};
use sweep_domain::entities::duplicates::{DuplicateReport, KeepRule, keeps_a_copy, smart_select};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::file_kind::FileCategory;
use sweep_domain::services::junk::JunkKind;
use sweep_infrastructure::drives::{Drive, list_drives};
use sweep_infrastructure::history_repo::JsonHistoryRepo;
use worker::{DupState, FilesState, RootState, Worker};

pub const ACT_SCAN: ActionId = 1;
pub const ACT_CANCEL_SCAN: ActionId = 2;
pub const ACT_PICK_FOLDER: ActionId = 3;
pub const ACT_TRASH_OPEN: ActionId = 4;
pub const ACT_TRASH_CANCEL: ActionId = 5;
pub const ACT_TRASH_CONFIRM: ActionId = 6;
pub const ACT_SELECT_ALL: ActionId = 7;
pub const ACT_SELECT_NONE: ActionId = 8;
pub const ACT_TOAST_DISMISS: ActionId = 9;
pub const ACT_SIDEBAR_TOGGLE: ActionId = 10;
pub const ACT_OPEN_FDA: ActionId = 11;
pub const ACT_EMPTY_TRASH_OPEN: ActionId = 12;
pub const ACT_EMPTY_TRASH_CANCEL: ActionId = 13;
pub const ACT_EMPTY_TRASH_CONFIRM: ActionId = 14;
pub const ACT_PAGE_BASE: ActionId = 20;
/// Plus the index in [`SizeFilter::ALL`].
pub const ACT_SIZE_BASE: ActionId = 40;
/// Plus the index in [`AgeFilter::ALL`].
pub const ACT_AGE_BASE: ActionId = 44;
/// Plus the index in [`TYPE_CHOICES`].
pub const ACT_TYPE_BASE: ActionId = 48;
pub const ACT_FILES_REFRESH: ActionId = 60;
pub const ACT_FILES_CANCEL: ActionId = 61;
pub const ACT_FILES_TRASH_OPEN: ActionId = 62;
pub const ACT_FILES_TRASH_CANCEL: ActionId = 63;
pub const ACT_FILES_TRASH_CONFIRM: ActionId = 64;
pub const ACT_FILES_CLEAR: ActionId = 65;
pub const ACT_DUP_FIND: ActionId = 30;
pub const ACT_DUP_CANCEL: ActionId = 31;
pub const ACT_DUP_KEEP_OLDEST: ActionId = 32;
pub const ACT_DUP_KEEP_NEWEST: ActionId = 33;
pub const ACT_DUP_CLEAR: ActionId = 34;
pub const ACT_DUP_TRASH_OPEN: ActionId = 35;
pub const ACT_DUP_TRASH_CANCEL: ActionId = 36;
pub const ACT_DUP_TRASH_CONFIRM: ActionId = 37;
pub const ACT_ROOT_BASE: ActionId = 100;
pub const ACT_DRILL_BASE: ActionId = 200;
pub const ACT_CRUMB_BASE: ActionId = 300;
pub const ACT_GROUP_TOGGLE_BASE: ActionId = 400;
pub const ACT_GROUP_EXPAND_BASE: ActionId = 500;
/// Plus the drive's index in [`SweepApp::drives`].
pub const ACT_DRIVE_BASE: ActionId = 600;
/// Plus the record's index in the history (oldest first).
pub const ACT_UNDO_BASE: ActionId = 1_000;
pub const ACT_JUNK_BASE: ActionId = 10_000;
/// Plus the file's index in the flattened duplicate groups.
pub const ACT_DUP_FILE_BASE: ActionId = 1_000_000;
/// Plus the file's index in [`SweepApp::file_matches`].
pub const ACT_FILE_BASE: ActionId = 3_000_000;

/// Type filters on the Largest files page; `None` is every type.
pub const TYPE_CHOICES: [Option<FileCategory>; 7] = [
    None,
    Some(FileCategory::DiskImages),
    Some(FileCategory::Archives),
    Some(FileCategory::Video),
    Some(FileCategory::Audio),
    Some(FileCategory::Images),
    Some(FileCategory::Documents),
];

/// Smaller files are not worth comparing.
pub const DUP_MIN_SIZE: u64 = 1024 * 1024;
const DRIVES_TTL: Duration = Duration::from_secs(5);

pub const PAGE_OVERVIEW: usize = 0;
pub const PAGE_JUNK: usize = 1;
pub const PAGE_FILES: usize = 2;
pub const PAGE_DUPLICATES: usize = 3;
pub const PAGE_HISTORY: usize = 4;
pub const PAGE_ORGANIZE: usize = 5;
pub const PAGE_TRASH: usize = 6;
const PAGE_COUNT: usize = 7;

pub struct SweepApp {
    theme: EayTheme,
    root: PathBuf,
    roots: Vec<PathBuf>,
    /// Mounted drives, re-read at most every [`DRIVES_TTL`] (on the next click).
    drives: Vec<Drive>,
    drives_at: Instant,
    worker: Worker,
    selected: HashSet<PathBuf>,
    confirm_open: bool,
    empty_trash_open: bool,
    page: usize,
    sidebar_collapsed: bool,
    expanded: HashSet<JunkKind>,
    dup_selected: HashSet<PathBuf>,
    dup_confirm_open: bool,
    file_filter: FileFilter,
    file_selected: HashSet<PathBuf>,
    files_confirm_open: bool,
    /// Id of the last toast the user closed.
    dismissed_notice: u64,
}

impl SweepApp {
    fn new() -> Self {
        let home = home_dir();
        let arg = std::env::args_os()
            .nth(1)
            .and_then(|a| std::fs::canonicalize(a).ok());
        let mut roots: Vec<PathBuf> = arg.iter().cloned().collect();
        if let Some(h) = &home {
            roots.push(h.clone());
            roots.extend(["Downloads", "Documents", "Developer"].map(|d| h.join(d)));
        }
        let mut seen = HashSet::new();
        roots.retain(|p| p.is_dir() && seen.insert(p.clone()));
        let root = roots.first().cloned().unwrap_or_else(|| PathBuf::from("/"));
        let app = Self {
            theme: EayTheme::default(),
            root,
            roots,
            drives: list_drives(),
            drives_at: Instant::now(),
            worker: history_file().map_or_else(Worker::default, |p| {
                Worker::with_history(Arc::new(JsonHistoryRepo::new(p)))
            }),
            selected: HashSet::new(),
            confirm_open: false,
            empty_trash_open: false,
            page: PAGE_OVERVIEW,
            sidebar_collapsed: false,
            expanded: HashSet::new(),
            dup_selected: HashSet::new(),
            dup_confirm_open: false,
            file_filter: FileFilter::default(),
            file_selected: HashSet::new(),
            files_confirm_open: false,
            dismissed_notice: 0,
        };
        // An explicit folder argument means "scan this now".
        if arg.is_some() {
            app.worker.scan(app.root.clone());
        }
        app
    }

    /// Starts a fresh background scan of the current folder (no-op if one is running).
    fn rescan(&self) {
        self.worker.scan(self.root.clone());
    }

    /// Navigates to `root`. Never blocks: other scans keep running in the background, and
    /// a folder without a report yet gets its own background scan.
    fn open(&mut self, root: PathBuf) {
        if root != self.root {
            self.selected.clear();
            self.expanded.clear();
            self.confirm_open = false;
            self.dup_selected.clear();
            self.dup_confirm_open = false;
            self.file_selected.clear();
            self.files_confirm_open = false;
        }
        self.root = root;
        if !self.worker.has_result(&self.root) {
            self.worker.scan(self.root.clone());
        }
        self.ensure_file_list();
    }

    /// A filter needs the folder's big-file listing: start it once.
    fn ensure_file_list(&self) {
        if self.file_filter.is_active()
            && matches!(self.worker.files_state(&self.root), FilesState::Idle)
        {
            self.worker.list_files(self.root.clone());
        }
    }

    fn set_filter(&mut self, filter: FileFilter) {
        self.file_filter = filter;
        self.file_selected.clear();
        self.ensure_file_list();
    }

    /// Files matching the filter, largest first; empty until the listing is ready.
    pub(crate) fn file_matches(&self) -> Vec<ScannedFile> {
        let FilesState::Ready(files) = self.worker.files_state(&self.root) else {
            return Vec::new();
        };
        let now = chrono::Utc::now().timestamp();
        self.file_filter
            .apply(&files, now)
            .into_iter()
            .cloned()
            .collect()
    }

    pub(crate) fn selected_files(&self) -> Vec<TrashItem> {
        self.file_matches()
            .into_iter()
            .filter(|f| self.file_selected.contains(&f.path))
            .map(|f| TrashItem {
                path: f.path,
                bytes: f.size,
                reason: "Large file picked with the file filter".into(),
            })
            .collect()
    }

    fn with_report<T>(&self, f: impl FnOnce(&ScanReport) -> T) -> Option<T> {
        match self.worker.state(&self.root) {
            RootState::Ready { report, .. } => Some(f(&report)),
            _ => None,
        }
    }

    fn pick_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_directory(&self.root)
            .pick_folder()
        else {
            return;
        };
        if !self.roots.contains(&dir) {
            self.roots.insert(0, dir.clone());
        }
        self.open(dir);
    }

    fn toggle_group(&mut self, kind: JunkKind) {
        let paths: Vec<PathBuf> = self
            .with_report(|r| {
                r.junk
                    .iter()
                    .filter(|j| j.kind == kind)
                    .map(|j| j.path.clone())
                    .collect()
            })
            .unwrap_or_default();
        if paths.iter().all(|p| self.selected.contains(p)) {
            paths.iter().for_each(|p| {
                self.selected.remove(p);
            });
        } else {
            self.selected.extend(paths);
        }
    }

    fn selected_junk(&self) -> Vec<TrashItem> {
        self.with_report(|r| {
            r.junk
                .iter()
                .filter(|j| self.selected.contains(&j.path))
                .map(TrashItem::from)
                .collect()
        })
        .unwrap_or_default()
    }

    fn dup_report(&self) -> Option<Arc<DuplicateReport>> {
        match self.worker.dup_state(&self.root) {
            DupState::Ready(report) => Some(report),
            _ => None,
        }
    }

    /// Toggles one copy; selecting the last unselected copy of a group is refused.
    fn toggle_dup_file(&mut self, flat: usize) {
        let Some(r) = self.dup_report() else { return };
        let Some(g) = r
            .groups
            .iter()
            .scan(0, |start, g| {
                let s = *start;
                *start += g.files.len();
                Some((s, g))
            })
            .find(|(s, g)| (*s..s + g.files.len()).contains(&flat))
        else {
            return;
        };
        let (start, g) = g;
        let path = &g.files[flat - start].path;
        if !self.dup_selected.remove(path) {
            let kept = g
                .files
                .iter()
                .filter(|f| !self.dup_selected.contains(&f.path))
                .count();
            if kept > 1 {
                self.dup_selected.insert(path.clone());
            }
        }
    }

    pub(crate) fn selected_dups(&self) -> Vec<TrashItem> {
        let Some(r) = self.dup_report() else {
            return Vec::new();
        };
        if !keeps_a_copy(&r.groups, &self.dup_selected) {
            return Vec::new(); // never trash every copy of a file
        }
        r.groups
            .iter()
            .flat_map(|g| {
                let keep = g
                    .files
                    .iter()
                    .find(|f| !self.dup_selected.contains(&f.path));
                let reason = keep.map_or_else(String::new, |k| {
                    format!("Duplicate of {}", k.path.display())
                });
                g.files
                    .iter()
                    .filter(|f| self.dup_selected.contains(&f.path))
                    .map(move |f| TrashItem {
                        path: f.path.clone(),
                        bytes: g.size,
                        reason: reason.clone(),
                    })
            })
            .collect()
    }
}

impl EayApp for SweepApp {
    fn title(&self) -> &str {
        "eay-sweep"
    }

    fn theme(&self) -> &EayTheme {
        &self.theme
    }

    fn on_action(&mut self, action: ActionId) {
        let index = |base: ActionId| (action - base) as usize;
        if self.drives_at.elapsed() > DRIVES_TTL {
            self.drives = list_drives();
            self.drives_at = Instant::now();
        }
        match action {
            ACT_SCAN => self.rescan(),
            ACT_CANCEL_SCAN => self.worker.cancel(&self.root),
            ACT_PICK_FOLDER => self.pick_folder(),
            ACT_TRASH_OPEN => self.confirm_open = !self.selected.is_empty(),
            ACT_TRASH_CANCEL => self.confirm_open = false,
            ACT_TRASH_CONFIRM => {
                self.confirm_open = false;
                let items = self.selected_junk();
                self.selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                }
            }
            ACT_DUP_FIND => {
                self.dup_selected.clear();
                self.worker.find_duplicates(self.root.clone(), DUP_MIN_SIZE);
            }
            ACT_DUP_CANCEL => self.worker.cancel_duplicates(&self.root),
            ACT_DUP_KEEP_OLDEST | ACT_DUP_KEEP_NEWEST => {
                let rule = if action == ACT_DUP_KEEP_OLDEST {
                    KeepRule::Oldest
                } else {
                    KeepRule::Newest
                };
                if let Some(r) = self.dup_report() {
                    self.dup_selected = smart_select(&r.groups, rule).into_iter().collect();
                }
            }
            ACT_DUP_CLEAR => self.dup_selected.clear(),
            ACT_DUP_TRASH_OPEN => self.dup_confirm_open = !self.dup_selected.is_empty(),
            ACT_DUP_TRASH_CANCEL => self.dup_confirm_open = false,
            ACT_DUP_TRASH_CONFIRM => {
                self.dup_confirm_open = false;
                let items = self.selected_dups();
                self.dup_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "file");
                }
            }
            a if (ACT_SIZE_BASE..ACT_AGE_BASE).contains(&a) => {
                if let Some(&size) = SizeFilter::ALL.get(index(ACT_SIZE_BASE)) {
                    self.set_filter(FileFilter {
                        size,
                        ..self.file_filter
                    });
                }
            }
            a if (ACT_AGE_BASE..ACT_TYPE_BASE).contains(&a) => {
                if let Some(&age) = AgeFilter::ALL.get(index(ACT_AGE_BASE)) {
                    self.set_filter(FileFilter {
                        age,
                        ..self.file_filter
                    });
                }
            }
            a if (ACT_TYPE_BASE..ACT_FILES_REFRESH).contains(&a) => {
                if let Some(&category) = TYPE_CHOICES.get(index(ACT_TYPE_BASE)) {
                    self.set_filter(FileFilter {
                        category,
                        ..self.file_filter
                    });
                }
            }
            ACT_FILES_REFRESH => {
                self.file_selected.clear();
                self.worker.list_files(self.root.clone());
            }
            ACT_FILES_CANCEL => self.worker.cancel_files(&self.root),
            ACT_FILES_CLEAR => self.file_selected.clear(),
            ACT_FILES_TRASH_OPEN => self.files_confirm_open = !self.file_selected.is_empty(),
            ACT_FILES_TRASH_CANCEL => self.files_confirm_open = false,
            ACT_FILES_TRASH_CONFIRM => {
                self.files_confirm_open = false;
                let items = self.selected_files();
                self.file_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "file");
                }
            }
            ACT_SELECT_ALL => {
                let all = self.with_report(|r| r.junk.iter().map(|j| j.path.clone()).collect());
                self.selected = all.unwrap_or_default();
            }
            ACT_SELECT_NONE => self.selected.clear(),
            ACT_TOAST_DISMISS => {
                self.dismissed_notice = self.worker.notice().map_or(0, |n| n.id);
            }
            ACT_SIDEBAR_TOGGLE => self.sidebar_collapsed = !self.sidebar_collapsed,
            a if (ACT_PAGE_BASE..ACT_PAGE_BASE + PAGE_COUNT as u64).contains(&a) => {
                self.page = index(ACT_PAGE_BASE);
                if self.page == PAGE_TRASH
                    && let Some(trash) = trash_dir()
                    && !self.worker.has_result(&trash)
                {
                    self.worker.scan(trash);
                }
            }
            ACT_OPEN_FDA => open_full_disk_access_settings(),
            ACT_EMPTY_TRASH_OPEN => self.empty_trash_open = true,
            ACT_EMPTY_TRASH_CANCEL => self.empty_trash_open = false,
            ACT_EMPTY_TRASH_CONFIRM => {
                self.empty_trash_open = false;
                if let Some(trash) = trash_dir() {
                    self.worker.empty_trash(trash);
                }
            }
            a if (ACT_ROOT_BASE..ACT_DRILL_BASE).contains(&a) => {
                if let Some(r) = self.roots.get(index(ACT_ROOT_BASE)).cloned() {
                    self.open(r);
                }
            }
            a if (ACT_DRILL_BASE..ACT_CRUMB_BASE).contains(&a) => {
                let dir = self
                    .with_report(|r| {
                        r.children
                            .get(index(ACT_DRILL_BASE))
                            .map(|c| c.path.clone())
                    })
                    .flatten()
                    .filter(|p| p.is_dir());
                if let Some(dir) = dir {
                    self.open(dir);
                }
            }
            a if (ACT_CRUMB_BASE..ACT_GROUP_TOGGLE_BASE).contains(&a) => {
                let crumbs: Vec<&Path> = self.root.ancestors().collect();
                // Crumbs are shown root-first, ancestors() is leaf-first.
                if let Some(dir) = crumbs.iter().rev().nth(index(ACT_CRUMB_BASE)) {
                    let dir = dir.to_path_buf();
                    self.open(dir);
                }
            }
            a if (ACT_GROUP_TOGGLE_BASE..ACT_GROUP_EXPAND_BASE).contains(&a) => {
                if let Some(&kind) = JunkKind::ALL.get(index(ACT_GROUP_TOGGLE_BASE)) {
                    self.toggle_group(kind);
                }
            }
            a if (ACT_DRIVE_BASE..ACT_UNDO_BASE).contains(&a) => {
                if let Some(d) = self.drives.get(index(ACT_DRIVE_BASE)) {
                    self.page = PAGE_OVERVIEW;
                    self.open(d.mount.clone());
                }
            }
            a if (ACT_GROUP_EXPAND_BASE..ACT_GROUP_EXPAND_BASE + 100).contains(&a) => {
                if let Some(&kind) = JunkKind::ALL.get(index(ACT_GROUP_EXPAND_BASE))
                    && !self.expanded.remove(&kind)
                {
                    self.expanded.insert(kind);
                }
            }
            a if a >= ACT_FILE_BASE => {
                if let Some(f) = self.file_matches().get(index(ACT_FILE_BASE))
                    && !self.file_selected.remove(&f.path)
                {
                    self.file_selected.insert(f.path.clone());
                }
            }
            a if a >= ACT_DUP_FILE_BASE => self.toggle_dup_file(index(ACT_DUP_FILE_BASE)),
            a if (ACT_UNDO_BASE..ACT_JUNK_BASE).contains(&a) => {
                if let Some(r) = self.worker.history().get(index(ACT_UNDO_BASE)) {
                    self.worker.undo(r.id);
                }
            }
            a if a >= ACT_JUNK_BASE => {
                if let Some(path) = self
                    .with_report(|r| r.junk.get(index(ACT_JUNK_BASE)).map(|j| j.path.clone()))
                    .flatten()
                    && !self.selected.remove(&path)
                {
                    self.selected.insert(path);
                }
            }
            _ => {}
        }
    }

    fn view(&self, arena: &mut UiArena, theme: &EayTheme) -> NodeId {
        view::root(self, arena, theme)
    }
}

/// The user's home folder: `HOME` on macOS/Linux, `USERPROFILE` on Windows.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// `~/Library/Application Support/eay-sweep/history.json` on macOS, `%APPDATA%` on Windows,
/// the XDG data dir elsewhere.
fn history_file() -> Option<PathBuf> {
    let dir = if cfg!(target_os = "macos") {
        home_dir()?.join("Library/Application Support")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(home_dir()?.join(".local/share")))?
    };
    Some(dir.join("eay-sweep/history.json"))
}

/// Worker key for the Windows Recycle Bin.
pub const RECYCLE_BIN: &str = "Recycle Bin";

/// The folder scanned to show the Trash size.
pub fn trash_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(home_dir()?.join(".Trash"))
    } else if cfg!(windows) {
        // Not a real folder: the worker reads every drive's Recycle Bin through the OS API.
        Some(PathBuf::from(RECYCLE_BIN))
    } else {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(home_dir()?.join(".local/share")))?;
        Some(data.join("Trash/files"))
    }
}

/// Opens System Settings at Privacy & Security > Full Disk Access.
fn open_full_disk_access_settings() {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .spawn();
}

fn main() -> eayui_core::Result<()> {
    run_app(SweepApp::new())
}
