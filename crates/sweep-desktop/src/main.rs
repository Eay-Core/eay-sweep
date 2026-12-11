//! eay-sweep desktop app: scan a folder, see where the space went, trash regenerable junk.

mod view;
mod worker;

use eayui_core::app::{EayApp, run_app};
use eayui_core::{ActionId, EayTheme, NodeId, UiArena};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use sweep_domain::entities::scan_report::JunkCandidate;
use worker::{Status, Worker};

pub const ACT_SCAN: ActionId = 1;
pub const ACT_UP: ActionId = 2;
pub const ACT_TRASH_OPEN: ActionId = 3;
pub const ACT_TRASH_CANCEL: ActionId = 4;
pub const ACT_TRASH_CONFIRM: ActionId = 5;
pub const ACT_SELECT_ALL: ActionId = 6;
pub const ACT_SELECT_NONE: ActionId = 7;
pub const ACT_ROOT_BASE: ActionId = 100;
pub const ACT_DRILL_BASE: ActionId = 200;
pub const ACT_JUNK_BASE: ActionId = 1000;

pub struct SweepApp {
    theme: EayTheme,
    root: PathBuf,
    roots: Vec<PathBuf>,
    worker: Worker,
    selected: HashSet<PathBuf>,
    confirm_open: bool,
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
            worker: Worker::new(),
            selected: HashSet::new(),
            confirm_open: false,
        };
        // An explicit folder argument means "scan this now".
        if arg.is_some() {
            app.worker.scan(app.root.clone());
        }
        app
    }

    fn scan(&mut self, root: PathBuf) {
        if self.worker.status().busy() {
            return;
        }
        self.root = root;
        self.selected.clear();
        self.worker.scan(self.root.clone());
    }

    /// Junk candidates from the current report, optionally only the selected ones.
    fn junk(&self, only_selected: bool) -> Vec<JunkCandidate> {
        match &*self.worker.status() {
            Status::Ready { report, .. } => report
                .junk
                .iter()
                .filter(|j| !only_selected || self.selected.contains(&j.path))
                .cloned()
                .collect(),
            _ => Vec::new(),
        }
    }

    fn child_dir(&self, index: usize) -> Option<PathBuf> {
        match &*self.worker.status() {
            Status::Ready { report, .. } => report
                .children
                .get(index)
                .map(|c| c.path.clone())
                .filter(|p| p.is_dir()),
            _ => None,
        }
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
        match action {
            ACT_SCAN => self.scan(self.root.clone()),
            ACT_UP => {
                if let Some(parent) = self.root.parent().map(Path::to_path_buf) {
                    self.scan(parent);
                }
            }
            ACT_TRASH_OPEN => self.confirm_open = !self.selected.is_empty(),
            ACT_TRASH_CANCEL => self.confirm_open = false,
            ACT_TRASH_CONFIRM => {
                self.confirm_open = false;
                let items = self.junk(true);
                self.selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items);
                }
            }
            ACT_SELECT_ALL => {
                self.selected = self.junk(false).into_iter().map(|j| j.path).collect()
            }
            ACT_SELECT_NONE => self.selected.clear(),
            a if (ACT_ROOT_BASE..ACT_DRILL_BASE).contains(&a) => {
                if let Some(r) = self.roots.get((a - ACT_ROOT_BASE) as usize).cloned() {
                    self.scan(r);
                }
            }
            a if (ACT_DRILL_BASE..ACT_JUNK_BASE).contains(&a) => {
                if let Some(dir) = self.child_dir((a - ACT_DRILL_BASE) as usize) {
                    self.scan(dir);
                }
            }
            a if a >= ACT_JUNK_BASE => {
                let junk = self.junk(false);
                if let Some(j) = junk.get((a - ACT_JUNK_BASE) as usize)
                    && !self.selected.remove(&j.path)
                {
                    self.selected.insert(j.path.clone());
                }
            }
            _ => {}
        }
    }

    fn view(&self, arena: &mut UiArena, theme: &EayTheme) -> NodeId {
        view::root(self, arena, theme)
    }
}

fn main() -> eayui_core::Result<()> {
    run_app(SweepApp::new())
}
