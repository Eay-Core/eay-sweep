//! eay-sweep desktop app: scan a folder, see where the space went, trash regenerable junk.

mod view;
mod worker;

use eayui_core::app::{EayApp, run_app};
use eayui_core::{ActionId, EayTheme, NodeId, UiArena};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use sweep_domain::entities::scan_report::{JunkCandidate, ScanReport};
use sweep_domain::services::junk::JunkKind;
use worker::{RootState, Worker};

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
pub const ACT_ROOT_BASE: ActionId = 100;
pub const ACT_DRILL_BASE: ActionId = 200;
pub const ACT_CRUMB_BASE: ActionId = 300;
pub const ACT_GROUP_TOGGLE_BASE: ActionId = 400;
pub const ACT_GROUP_EXPAND_BASE: ActionId = 500;
pub const ACT_JUNK_BASE: ActionId = 10_000;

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
    worker: Worker,
    selected: HashSet<PathBuf>,
    confirm_open: bool,
    empty_trash_open: bool,
    page: usize,
    sidebar_collapsed: bool,
    expanded: HashSet<JunkKind>,
    /// Id of the last toast the user closed.
    dismissed_notice: u64,
}

impl SweepApp {
    fn new() -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let arg = std::env::args_os()
            .nth(1)
            .and_then(|a| std::fs::canonicalize(a).ok());
        let mut roots: Vec<PathBuf> = arg.iter().cloned().collect();
        if let Some(h) = &home {
            roots.push(h.clone());
            roots.extend(["Downloads", "Documents", "Developer"].map(|d| h.join(d)));
        }
        roots.retain(|p| p.is_dir());
        roots.dedup();
        let root = roots.first().cloned().unwrap_or_else(|| PathBuf::from("/"));
        let app = Self {
            theme: EayTheme::default(),
            root,
            roots,
            worker: Worker::default(),
            selected: HashSet::new(),
            confirm_open: false,
            empty_trash_open: false,
            page: PAGE_OVERVIEW,
            sidebar_collapsed: false,
            expanded: HashSet::new(),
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
        }
        self.root = root;
        if !self.worker.has_result(&self.root) {
            self.worker.scan(self.root.clone());
        }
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

    fn selected_junk(&self) -> Vec<JunkCandidate> {
        self.with_report(|r| {
            r.junk
                .iter()
                .filter(|j| self.selected.contains(&j.path))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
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
                    self.worker.clean(self.root.clone(), items);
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
            a if (ACT_GROUP_EXPAND_BASE..ACT_GROUP_EXPAND_BASE + 100).contains(&a) => {
                if let Some(&kind) = JunkKind::ALL.get(index(ACT_GROUP_EXPAND_BASE))
                    && !self.expanded.remove(&kind)
                {
                    self.expanded.insert(kind);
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

/// The user's Trash folder (macOS only).
pub fn trash_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".Trash"))
    } else {
        None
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
