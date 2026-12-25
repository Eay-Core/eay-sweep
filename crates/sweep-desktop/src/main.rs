//! eay-sweep desktop app: scan a folder, see where the space went, trash regenerable junk.
// No console window behind the app in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod ids;
mod prefs;
mod queries;
#[cfg(test)]
mod site_shots;
mod toasts;
#[cfg(test)]
mod ui_tests;
mod view;
mod worker;

pub use ids::*;

use eayui_core::app::{AppHandle, DroppedFile, EayApp, WindowConfig, run_app};
use eayui_core::{ActionId, ClipboardData, ColorRole, EayTheme, NodeId, Rgba, UiArena};
use prefs::{Background, GlassBlur, Preferences, TOAST_DURATION_CHOICES, ThemeChoice};

#[cfg(target_os = "macos")]
const APP_ICON: &[u8] = include_bytes!("../../../assets/eay-sweep.icns");
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sweep_application::ports::ScannedFile;
use sweep_application::use_cases::clean_junk::TrashItem;
use sweep_application::use_cases::filter_files::{AgeFilter, FileFilter, SizeFilter};
use sweep_domain::entities::apps::InstalledApp;
use sweep_domain::entities::backup::{BackupMode, BackupTarget};
use sweep_domain::entities::clutter::ClutterKind;
use sweep_domain::entities::dev_deep::DeepCategory;
use sweep_domain::entities::duplicates::{DuplicateReport, KeepRule, keeps_a_copy, smart_select};
use sweep_domain::entities::file_index::{ExplorerSort, IndexEntry};
use sweep_domain::entities::repo::RepoAgeFilter;
use sweep_domain::entities::rules::{AutomationRule, RuleAction};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::file_kind::FileCategory;
use sweep_domain::services::junk::{JunkKind, OpenApp, cache_in_use};
use sweep_domain::value_objects::exclusions::Exclusions;
use sweep_infrastructure::clutter::reveal_in_file_manager;
use sweep_infrastructure::drives::{Drive, list_drives};
use sweep_infrastructure::exclusions::app_data_dir;
use sweep_infrastructure::history_repo::JsonHistoryRepo;
use uuid::Uuid;
use winit::keyboard::{ModifiersState, NamedKey};
use worker::{
    AppsState, ClutterState, DeepState, DupState, FilesState, FolderPurpose, IndexState, PlanState,
    ReposState, RootState, SystemState, Worker,
};

/// Typed message wrapper for eayui so existing numeric `ACT_*` IDs
/// stay compact and collide-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SweepMsg(pub u64);
impl eayui_core::Message for SweepMsg {}

/// Convert a numeric action ID into a typed `SweepMsg`.
#[inline]
pub const fn msg(id: u64) -> SweepMsg {
    SweepMsg(id)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileChartMode {
    #[default]
    Donut,
    Pie,
    Radial,
    Bar,
}

impl FileChartMode {
    pub const ALL: [FileChartMode; 4] = [Self::Donut, Self::Pie, Self::Radial, Self::Bar];

    pub fn label(self) -> &'static str {
        match self {
            Self::Donut => "Donut",
            Self::Pie => "Pie",
            Self::Radial => "Radial",
            Self::Bar => "Bar",
        }
    }
}

/// The theme of the window. It shows the desktop only where the canvas is clear.
fn app_theme(dark: bool, glass: bool) -> EayTheme {
    let mut theme = brand_theme(dark);
    if glass {
        theme.colors.canvas = theme.colors.canvas.with_alpha(0.0);
    }
    theme
}

/// Unified Obsidian Dark / Alabaster Light brand theme matching `eay-core.github.io` & `eay-workspace`.
pub fn brand_theme(dark: bool) -> EayTheme {
    if dark {
        EayTheme::dark()
            .to_builder()
            .accent_hex("#E0A458")
            .color_hex(ColorRole::Canvas, "#0A0B0E")
            .color_hex(ColorRole::Surface, "#101217")
            .color_hex(ColorRole::Elevated, "#171A22")
            .color_hex(ColorRole::Border, "#212530")
            .color_hex(ColorRole::BorderStrong, "#2E3444")
            .color_hex(ColorRole::FocusRing, "#E0A458")
            .color_hex(ColorRole::Text, "#F1EFE9")
            .color_hex(ColorRole::TextSecondary, "#C7C4BC")
            .color_hex(ColorRole::TextMuted, "#8B91A1")
            .color_hex(ColorRole::OnAccent, "#0A0B0E")
            .chart_palette([
                Rgba::hex(0xE0A458),
                Rgba::hex(0x5EC48E),
                Rgba::hex(0x60A5FA),
                Rgba::hex(0xA78BFA),
                Rgba::hex(0xE07A5F),
            ])
            .build()
            .unwrap_or_else(|_| EayTheme::dark())
    } else {
        EayTheme::light()
            .to_builder()
            .accent_hex("#B45309")
            .color_hex(ColorRole::Canvas, "#FAFAF8")
            .color_hex(ColorRole::Surface, "#FFFFFF")
            .color_hex(ColorRole::Elevated, "#F2F1EC")
            .color_hex(ColorRole::Border, "#E4E2DC")
            .color_hex(ColorRole::FocusRing, "#B45309")
            .color_hex(ColorRole::Text, "#141518")
            .color_hex(ColorRole::TextMuted, "#686B78")
            .color_hex(ColorRole::OnAccent, "#FFFFFF")
            .chart_palette([
                Rgba::hex(0xB45309),
                Rgba::hex(0x15803D),
                Rgba::hex(0x2563EB),
                Rgba::hex(0x7C3AED),
                Rgba::hex(0xBE123C),
            ])
            .build()
            .unwrap_or_else(|_| EayTheme::light())
    }
}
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
/// Plus the file's index, when Shift is held: selects from the last picked file up to it.
pub const ACT_FILE_RANGE_BASE: ActionId = 4_000_000;
pub const ACT_REPO_ITEM_BASE: ActionId = 5_000_000;
pub const ACT_APP_TRASH_BASE: ActionId = 6_000_000;
pub const ACT_PLAN_STEP_BASE: ActionId = 7_000_000;
pub const ACT_SYS_KILL_BASE: ActionId = 8_000_000;
pub const ACT_DEEP_ITEM_BASE: ActionId = 9_000_000;
pub const ACT_CLUTTER_ITEM_BASE: ActionId = 10_000_000;
pub const ACT_REVEAL_LARGEST_BASE: ActionId = 11_000_000;
pub const ACT_REVEAL_REPO_BASE: ActionId = 11_100_000;
pub const ACT_REVEAL_APP_BASE: ActionId = 11_200_000;
pub const ACT_REVEAL_CLUTTER_BASE: ActionId = 11_300_000;
pub const ACT_REVEAL_JUNK_BASE: ActionId = 11_400_000;
pub const ACT_EXPLORER_ROW_BASE: ActionId = 12_000_000;
pub const ACT_EXPLORER_CRUMB_BASE: ActionId = 12_200_000;
pub const ACT_PALETTE_FILE_BASE: ActionId = 12_400_000;
pub const ACT_EXPLORER_DRILL_BASE: ActionId = 12_600_000;
pub const ACT_PALETTE_REVEAL_BASE: ActionId = 12_800_000;
pub const ACT_PALETTE_COPY_BASE: ActionId = 12_900_000;
pub const ACT_EXPLORE_LARGEST_BASE: ActionId = 13_000_000;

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
pub const PAGE_MAP: usize = 7;
pub const PAGE_REPOS: usize = 8;
pub const PAGE_APPS: usize = 9;
pub const PAGE_RULES: usize = 10;
pub const PAGE_SYSTEM: usize = 11;
pub const PAGE_DEV_DEEP: usize = 12;
pub const PAGE_CLUTTER: usize = 13;
pub const PAGE_EXPLORER: usize = 14;
pub const PAGE_PREFS: usize = 15;
pub const PAGE_BACKUP: usize = 16;
const PAGE_COUNT: usize = 17;

pub struct SweepApp {
    theme: EayTheme,
    dark_mode: bool,
    /// What the OS last reported, for [`ThemeChoice::System`].
    system_dark: bool,
    /// Set once the window runs.
    handle: Option<AppHandle>,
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
    /// The file picked last: where a Shift-click range starts.
    file_anchor: Option<PathBuf>,
    files_sort: ExplorerSort,
    files_confirm_open: bool,
    repo_age_filter: RepoAgeFilter,
    repo_selected: HashSet<PathBuf>,
    repo_confirm_open: bool,
    app_confirm_idx: Option<usize>,
    plan_excluded: HashSet<Uuid>,
    ai_prompt: String,
    sys_search: String,
    sys_dev_only: bool,
    sys_kill_confirm: Option<(u32, String)>,
    deep_cat_filter: Option<DeepCategory>,
    deep_selected: HashSet<PathBuf>,
    deep_confirm_open: bool,
    docker_prune_confirm_open: bool,
    clutter_filter: Option<ClutterKind>,
    clutter_selected: HashSet<PathBuf>,
    clutter_confirm_open: bool,
    rule_name: String,
    rule_exts: String,
    rule_age_days: u64,
    rule_action: RuleAction,
    rule_last_auto_check: Option<Instant>,
    chart_mode: FileChartMode,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    /// The palette was just opened: its search field takes the keyboard once it exists.
    palette_focus: std::cell::Cell<bool>,
    repo_query: String,
    app_query: String,
    files_query: String,
    explorer_dir: PathBuf,
    explorer_query: String,
    explorer_sort: ExplorerSort,
    explorer_selected: Option<PathBuf>,
    explorer_confirm_open: bool,
    dock_icon_set: bool,
    prefs: Preferences,
    toasts: toasts::Toasts,
    queries: queries::Queries,
    backup_mode: BackupMode,
    backup_compress: bool,
    backup_active_target: Option<Uuid>,
    backup_form_kind: view::backup::TargetFormKind,
    backup_name: String,
    backup_local_path: String,
    backup_s3_endpoint: String,
    backup_s3_region: String,
    backup_s3_bucket: String,
    backup_s3_prefix: String,
    backup_s3_access_key: String,
    backup_s3_secret_key: String,
    backup_dav_url: String,
    backup_dav_user: String,
    backup_dav_pass: String,
    backup_rclone_remote: String,
    backup_rclone_path: String,
}

impl SweepApp {
    fn new() -> Self {
        let home = home_dir();
        let arg = std::env::args_os()
            .nth(1)
            .and_then(|a| std::fs::canonicalize(a).ok())
            .map(plain_path);
        let mut roots: Vec<PathBuf> = arg.iter().cloned().collect();
        if let Some(h) = &home {
            roots.push(h.clone());
            roots.extend(["Downloads", "Documents", "Developer"].map(|d| h.join(d)));
        }
        let mut seen = HashSet::new();
        roots.retain(|p| p.is_dir() && seen.insert(p.clone()));
        let root = roots.first().cloned().unwrap_or_else(|| PathBuf::from("/"));
        let explorer_dir = root.clone();
        let prefs = Preferences::load(prefs_file().as_deref());
        let dark_mode = prefs.theme.is_dark(true);
        let mut app = Self {
            theme: app_theme(dark_mode, prefs.glass),
            dark_mode,
            system_dark: true,
            handle: None,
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
            file_anchor: None,
            files_sort: ExplorerSort::SizeDesc,
            files_confirm_open: false,
            repo_age_filter: RepoAgeFilter::All,
            repo_selected: HashSet::new(),
            repo_confirm_open: false,
            app_confirm_idx: None,
            plan_excluded: HashSet::new(),
            ai_prompt:
                "Organize loose files cleanly by type and flag stale installers (>30d) for Trash."
                    .into(),
            sys_search: String::new(),
            sys_dev_only: false,
            sys_kill_confirm: None,
            deep_cat_filter: None,
            deep_selected: HashSet::new(),
            deep_confirm_open: false,
            docker_prune_confirm_open: false,
            clutter_filter: None,
            clutter_selected: HashSet::new(),
            clutter_confirm_open: false,
            rule_name: String::new(),
            rule_exts: "dmg, pkg, zip".into(),
            rule_age_days: 30,
            rule_action: RuleAction::Trash,
            rule_last_auto_check: None,
            chart_mode: FileChartMode::Donut,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_focus: std::cell::Cell::new(false),
            repo_query: String::new(),
            app_query: String::new(),
            files_query: String::new(),
            explorer_dir,
            explorer_query: String::new(),
            explorer_sort: ExplorerSort::default(),
            explorer_selected: None,
            explorer_confirm_open: false,
            dock_icon_set: false,
            prefs,
            toasts: toasts::Toasts::default(),
            queries: queries::Queries::default(),
            backup_mode: BackupMode::Copy,
            backup_compress: false,
            backup_active_target: None,
            backup_form_kind: view::backup::TargetFormKind::Local,
            backup_name: String::new(),
            backup_local_path: String::new(),
            backup_s3_endpoint: String::new(),
            backup_s3_region: "auto".into(),
            backup_s3_bucket: String::new(),
            backup_s3_prefix: "eay-sweep".into(),
            backup_s3_access_key: String::new(),
            backup_s3_secret_key: String::new(),
            backup_dav_url: String::new(),
            backup_dav_user: String::new(),
            backup_dav_pass: String::new(),
            backup_rclone_remote: String::new(),
            backup_rclone_path: "eay-sweep".into(),
        };
        app.worker
            .set_notification_prefs(app.prefs.notify_on_scan, app.prefs.notify_on_clean);
        app.worker
            .init_rules(rules_file().as_deref(), home.as_deref());
        app.worker.init_exclusions(data_file("exclusions.json"));
        app.worker.init_saved_scans(data_file("scans"));
        app.worker.init_index_cache(data_file("file_index.bin"));
        app.worker.init_hash_cache(hash_cache_file());
        app.worker.init_backup(
            backup_targets_file().as_deref(),
            backup_history_file().as_deref(),
        );
        app.backup_active_target = app.worker.backup_targets().first().map(|t| t.id);
        // Quietly check GitHub Releases for a newer version on startup (if enabled).
        if app.prefs.auto_check_updates && !cfg!(test) {
            app.worker.check_for_updates(false);
        }
        // An explicit folder argument means "show me this one"; without it, only show what an
        // earlier run already knows about the home folder.
        if arg.is_some() {
            app.worker.open(app.root.clone());
        } else {
            app.worker.show_saved(app.root.clone());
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
            self.file_anchor = None;
            self.files_confirm_open = false;
            self.clutter_selected.clear();
            self.clutter_confirm_open = false;
            self.explorer_dir = root.clone();
            self.explorer_selected = None;
            self.explorer_confirm_open = false;
        }
        self.root = root;
        if !self.worker.has_result(&self.root) {
            self.worker.open(self.root.clone());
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

    pub(crate) fn selected_files(&self) -> Vec<TrashItem> {
        self.file_matches()
            .iter()
            .filter(|f| self.file_selected.contains(&f.path))
            .map(|f| TrashItem {
                path: f.path.clone(),
                bytes: f.size,
                reason: "Large file picked with the file filter".into(),
            })
            .collect()
    }

    pub(crate) fn selected_repo_artifacts(&self) -> Vec<TrashItem> {
        let ReposState::Ready(repos) = self.worker.repos_state() else {
            return Vec::new();
        };
        repos
            .iter()
            .filter(|r| self.repo_selected.contains(&r.path))
            .flat_map(|r| {
                let repo_name = r.name.clone();
                r.artifacts.iter().map(move |a| TrashItem {
                    path: a.path.clone(),
                    bytes: a.bytes,
                    reason: format!("Build artifact from {repo_name} ({})", a.label),
                })
            })
            .collect()
    }

    pub(crate) fn app_to_remove(&self) -> Option<InstalledApp> {
        let AppsState::Ready(apps) = self.worker.apps_state() else {
            return None;
        };
        apps.get(self.app_confirm_idx?).cloned()
    }

    /// The app to remove and what it left elsewhere.
    fn pending_app_removal(&self) -> Option<(TrashItem, Vec<TrashItem>)> {
        let app = self.app_to_remove()?;
        let item = TrashItem {
            path: app.app_path,
            bytes: app.app_bytes,
            reason: format!("Uninstalled app {}", app.name),
        };
        let leftovers = app
            .leftovers
            .into_iter()
            .map(|l| TrashItem {
                path: l.path,
                bytes: l.bytes,
                reason: format!("Leftover ({}) for {}", l.kind, app.name),
            })
            .collect();
        Some((item, leftovers))
    }

    /// Drops the removal of an app that is open: it would write its files again.
    fn refuse_open_app(&mut self) {
        let Some(app) = self.app_to_remove() else {
            return;
        };
        let id = app.bundle_id.as_deref();
        if open_apps().iter().any(|o| Some(o.id.as_str()) == id) {
            self.app_confirm_idx = None;
            self.worker.notify(
                "The app is open",
                format!("Quit {} first, then remove it.", app.name),
                false,
            );
        }
    }

    pub(crate) fn selected_deep_items(&self) -> Vec<TrashItem> {
        let DeepState::Ready(report) = self.worker.deep_state() else {
            return Vec::new();
        };
        report
            .items
            .iter()
            .filter(|i| self.deep_selected.contains(&i.path))
            .map(|i| TrashItem {
                path: i.path.clone(),
                bytes: i.size_bytes,
                reason: format!("Deep dev cache: {} ({})", i.label, i.category.label()),
            })
            .collect()
    }

    pub(crate) fn selected_clutter_items(&self) -> Vec<TrashItem> {
        let ClutterState::Ready(items) = self.worker.clutter_state() else {
            return Vec::new();
        };
        items
            .iter()
            .filter(|i| self.clutter_selected.contains(&i.path))
            .map(|i| TrashItem {
                path: i.path.clone(),
                bytes: i.size_bytes,
                reason: format!("Clutter sweep ({})", i.kind.label()),
            })
            .collect()
    }

    fn with_report<T>(&self, f: impl FnOnce(&ScanReport) -> T) -> Option<T> {
        match self.worker.state(&self.root) {
            RootState::Ready { report, .. } => Some(f(&report)),
            _ => None,
        }
    }

    /// Handles folders picked in a dialog since the last frame.
    fn take_picked_folders(&mut self) {
        for (purpose, dir) in self.worker.take_picked() {
            match purpose {
                FolderPurpose::Open => self.add_root(dir),
                FolderPurpose::BackupTarget => self.backup_local_path = dir.display().to_string(),
                FolderPurpose::Exclude => self.exclude(dir),
            }
        }
    }

    /// Lists `dir` under Locations and opens it.
    fn add_root(&mut self, dir: PathBuf) {
        if !self.roots.contains(&dir) {
            self.roots.insert(0, dir.clone());
        }
        self.open(dir);
    }

    /// Applies the chosen theme, or the one of the OS.
    fn apply_theme(&mut self) {
        self.dark_mode = self.prefs.theme.is_dark(self.system_dark);
        self.theme = app_theme(self.dark_mode, self.prefs.glass);
    }

    fn set_theme(&mut self, choice: ThemeChoice) {
        self.prefs.theme = choice;
        self.prefs.save(prefs_file().as_deref());
        self.apply_theme();
    }

    /// Shows `path` selected in its folder on the Explorer page.
    fn show_in_explorer(&mut self, path: PathBuf) {
        if let Some(parent) = path.parent() {
            self.explorer_dir = parent.to_path_buf();
        }
        self.explorer_selected = Some(path);
        self.explorer_query.clear();
        self.page = PAGE_EXPLORER;
    }

    /// Copies without blocking the window; the outcome comes back as a toast.
    fn copy(&self, data: ClipboardData) {
        if let Some(handle) = &self.handle {
            handle.write_clipboard(data, |r| {
                msg(if r.is_ok() {
                    ACT_COPY_DONE
                } else {
                    ACT_COPY_FAILED
                })
            });
        }
    }

    /// Adds `dir` to the exclusion list: it is never scanned or cleaned from now on.
    fn exclude(&mut self, dir: PathBuf) {
        let mut list = (*self.worker.exclusions()).clone();
        let shown = dir.display().to_string();
        if !list.add(dir) {
            let why = "It is a whole drive, or already covered by an excluded folder.";
            self.worker
                .notify("Not excluded", format!("{shown}: {why}"), false);
            return;
        }
        self.apply_exclusions(list);
        self.worker.notify(
            "Folder excluded",
            format!("{shown} is no longer scanned or cleaned."),
            true,
        );
    }

    fn apply_exclusions(&mut self, list: Exclusions) {
        // What is picked now may sit in a folder that just became off limits.
        self.selected.clear();
        self.dup_selected.clear();
        self.file_selected.clear();
        self.repo_selected.clear();
        self.deep_selected.clear();
        self.clutter_selected.clear();
        self.plan_excluded.clear();
        self.explorer_selected = None;
        self.worker.set_exclusions(list, &self.root);
        self.ensure_file_list();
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

    /// Unselects the caches of apps that are open: an app can break when they disappear.
    fn keep_open_app_caches(&mut self) {
        let open = open_apps();
        let in_use = self
            .with_report(|r| {
                r.junk
                    .iter()
                    .filter(|j| {
                        matches!(j.kind, JunkKind::AppCache | JunkKind::WindowsBrowserCache)
                    })
                    .filter(|j| self.selected.contains(&j.path))
                    .filter_map(|j| {
                        Some((j.path.clone(), cache_in_use(&j.path, &open)?.name.clone()))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut names = BTreeSet::new();
        for (path, name) in in_use {
            self.selected.remove(&path);
            names.insert(name);
        }
        if !names.is_empty() {
            let names = Vec::from_iter(names).join(", ");
            self.worker.notify(
                "Caches in use were left out",
                format!("Quit these apps to clean their caches: {names}"),
                false,
            );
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
    type Msg = SweepMsg;

    fn update(&mut self, msg: Self::Msg) {
        self.on_action(msg.0);
    }

    fn on_drag(&mut self, msg: Self::Msg, x: f32, _y: f32) {
        let value = match msg.0 {
            ACT_GLASS_TRANSPARENCY => &mut self.prefs.glass_transparency,
            ACT_GLASS_SHINE => &mut self.prefs.glass_shine,
            _ => return,
        };
        // In steps of 5, so a drag does not write the file for every pixel.
        let new = (x.clamp(0.0, 1.0) * 20.0).round() as u8 * 5;
        if *value != new {
            *value = new;
            self.prefs.save(prefs_file().as_deref());
        }
    }

    fn title(&self) -> &str {
        "eay-sweep"
    }

    fn window(&self) -> WindowConfig {
        // shortcut: only macOS has been looked at, turn it on for Windows 11 after a check there.
        WindowConfig::new().transparent(cfg!(target_os = "macos"))
    }

    fn theme(&self) -> &EayTheme {
        &self.theme
    }

    fn on_system_theme(&mut self, dark: bool) {
        self.system_dark = dark;
        self.apply_theme();
    }

    fn on_file_drop(&mut self, file: DroppedFile, _pos: (f32, f32)) {
        let Some(path) = file.path().map(Path::to_path_buf) else {
            return;
        };
        // A row of the Explorer dragged and let go over this window is not a new folder.
        if self.page == PAGE_EXPLORER && self.explorer_entries().iter().any(|e| e.path == path) {
            return;
        }
        // Of a file, its folder is what can be scanned.
        let dir = if path.is_dir() {
            Some(path)
        } else {
            path.parent().map(Path::to_path_buf)
        };
        if let Some(dir) = dir {
            self.add_root(dir);
        }
    }

    fn on_field_change(&mut self, field: u64, text: &str) {
        match field {
            FIELD_PALETTE => {
                self.palette_query = text.to_string();
                self.palette_selected = 0;
            }
            FIELD_REPO_SEARCH => self.repo_query = text.to_string(),
            FIELD_APP_SEARCH => self.app_query = text.to_string(),
            FIELD_AI_PROMPT => self.ai_prompt = text.to_string(),
            FIELD_SYS_SEARCH => self.sys_search = text.to_string(),
            FIELD_RULE_NAME => self.rule_name = text.to_string(),
            FIELD_RULE_EXTS => self.rule_exts = text.to_string(),
            FIELD_FILES_SEARCH => self.files_query = text.to_string(),
            FIELD_EXPLORER_SEARCH => self.explorer_query = text.to_string(),
            FIELD_BACKUP_NAME => self.backup_name = text.to_string(),
            FIELD_BACKUP_LOCAL_PATH => self.backup_local_path = text.to_string(),
            FIELD_BACKUP_S3_ENDPOINT => self.backup_s3_endpoint = text.to_string(),
            FIELD_BACKUP_S3_REGION => self.backup_s3_region = text.to_string(),
            FIELD_BACKUP_S3_BUCKET => self.backup_s3_bucket = text.to_string(),
            FIELD_BACKUP_S3_PREFIX => self.backup_s3_prefix = text.to_string(),
            FIELD_BACKUP_S3_ACCESS_KEY => self.backup_s3_access_key = text.to_string(),
            FIELD_BACKUP_S3_SECRET_KEY => self.backup_s3_secret_key = text.to_string(),
            FIELD_BACKUP_DAV_URL => self.backup_dav_url = text.to_string(),
            FIELD_BACKUP_DAV_USER => self.backup_dav_user = text.to_string(),
            FIELD_BACKUP_DAV_PASS => self.backup_dav_pass = text.to_string(),
            FIELD_BACKUP_RCLONE_REMOTE => self.backup_rclone_remote = text.to_string(),
            FIELD_BACKUP_RCLONE_PATH => self.backup_rclone_path = text.to_string(),
            _ => {}
        }
    }

    fn on_field_submit(&mut self, field: u64) {
        if field == FIELD_PALETTE && self.palette_open {
            let chosen = view::palette_resolved_action(self, self.palette_selected);
            self.palette_open = false;
            if let Some(act) = chosen {
                self.on_action(act);
            }
            self.palette_query.clear();
        } else if field == FIELD_AI_PROMPT {
            self.plan_excluded.clear();
            let prompt = if self.ai_prompt.trim().is_empty() {
                AI_PRESETS[0].1.to_string()
            } else {
                self.ai_prompt.trim().to_string()
            };
            self.worker.draft_ai_plan(self.root.clone(), prompt);
        }
    }

    fn on_start(&mut self, handle: AppHandle) {
        self.handle = Some(handle.clone());
        self.worker.start(move || handle.request_redraw());
    }

    fn on_frame(&mut self, arena: &mut UiArena, _animated_theme: &EayTheme) {
        arena.thin_scrollbars = true;
        if !self.dock_icon_set {
            self.dock_icon_set = true;
            set_macos_dock_icon();
            extend_under_title_bar();
        }
        blur_desktop(
            view::backdrop::shows_desktop(&self.prefs, arena),
            self.dark_mode,
            self.prefs.glass_blur,
        );
        self.take_picked_folders();
        self.sync_index();
        self.toasts
            .advance(arena, self.worker.take_notices(), self.prefs.toast_secs);
        if self.prefs.rule_auto_check {
            let due = self
                .rule_last_auto_check
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(300));
            if due {
                self.rule_last_auto_check = Some(Instant::now());
                self.worker.count_rule_matches();
            }
        }
    }

    fn on_key_named(&mut self, key: NamedKey, _modifiers: ModifiersState) {
        if self.palette_open {
            match key {
                NamedKey::Escape => {
                    self.palette_open = false;
                    self.palette_query.clear();
                }
                NamedKey::ArrowDown => {
                    self.palette_selected = self.palette_selected.saturating_add(1);
                }
                NamedKey::ArrowUp => {
                    self.palette_selected = self.palette_selected.saturating_sub(1);
                }
                _ => {}
            }
            return;
        }
        if self.page == PAGE_EXPLORER {
            let entries = self.explorer_entries();
            if entries.is_empty() {
                return;
            }
            let cur = self
                .explorer_selected
                .as_ref()
                .and_then(|p| entries.iter().position(|e| &e.path == p));
            match key {
                NamedKey::ArrowDown => {
                    let next = cur.map_or(0, |i| (i + 1).min(entries.len() - 1));
                    self.explorer_selected = Some(entries[next].path.clone());
                }
                NamedKey::ArrowUp => {
                    let prev = cur.map_or(0, |i| i.saturating_sub(1));
                    self.explorer_selected = Some(entries[prev].path.clone());
                }
                NamedKey::Enter => {
                    if let Some(i) = cur {
                        let e = &entries[i];
                        if e.is_dir {
                            self.explorer_dir = e.path.clone();
                            self.explorer_selected = None;
                            self.explorer_query.clear();
                        } else if let Err(err) = open_path(&e.path) {
                            self.worker.notify("Could not open", err, false);
                        }
                    }
                }
                _ => {}
            }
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

/// Drops the `\\?\` prefix `canonicalize` adds on Windows, so a folder given on the command line
/// is the same one as when picked in a dialog.
fn plain_path(path: PathBuf) -> PathBuf {
    let plain = path
        .to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .filter(|p| p.as_bytes().get(1) == Some(&b':'))
        .map(PathBuf::from);
    plain.unwrap_or(path)
}

/// A file in the app's data folder. Tests have none, so they never touch the user's data.
fn data_file(name: &str) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    app_data_dir().map(|d| d.join(name))
}

fn history_file() -> Option<PathBuf> {
    data_file("history.json")
}

fn rules_file() -> Option<PathBuf> {
    data_file("rules.json")
}

fn hash_cache_file() -> Option<PathBuf> {
    data_file("hash_cache.json")
}

fn prefs_file() -> Option<PathBuf> {
    data_file("preferences.json")
}

fn backup_targets_file() -> Option<PathBuf> {
    data_file("backup_targets.json")
}

fn backup_history_file() -> Option<PathBuf> {
    data_file("backup_history.json")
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

/// Whether macOS lets the app read protected folders such as the Trash. Asked once, because a
/// change only counts after a restart.
pub fn full_disk_access() -> bool {
    static ACCESS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACCESS.get_or_init(|| {
        let denied = |e: std::io::Error| e.kind() == std::io::ErrorKind::PermissionDenied;
        trash_dir().is_none_or(|t| !std::fs::read_dir(t).is_err_and(denied))
    })
}

/// The apps that are open now. Only known on macOS: Windows itself refuses to move files in use.
fn open_apps() -> Vec<OpenApp> {
    #[cfg(target_os = "macos")]
    return objc2_app_kit::NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .map(|app| OpenApp {
            name: app
                .localizedName()
                .map_or_else(String::new, |s| s.to_string()),
            id: app
                .bundleIdentifier()
                .map_or_else(String::new, |s| s.to_string()),
        })
        .collect();
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

/// Opens System Settings at Privacy & Security > Full Disk Access.
fn open_full_disk_access_settings() {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .spawn();
}

/// Opens a file, folder, or URL with the OS default handler.
fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn main() -> eayui_core::Result<()> {
    run_app(SweepApp::new())
}

#[cfg(target_os = "macos")]
fn set_macos_dock_icon() {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(APP_ICON);
    if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
        let app = NSApplication::sharedApplication(mtm);
        unsafe { app.setApplicationIconImage(Some(&img)) };
    }
}

#[cfg(not(target_os = "macos"))]
fn set_macos_dock_icon() {}

/// Whether the desktop can show through the window. Tests have no window.
const SEE_THROUGH: bool = cfg!(all(target_os = "macos", not(test)));

/// Height of the title bar that the pages are drawn under.
const TITLE_BAR: f32 = if SEE_THROUGH { 28.0 } else { 0.0 };

/// Lets the window draw under its title bar, which is a grey strip over the glass otherwise.
#[cfg(target_os = "macos")]
fn extend_under_title_bar() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindowStyleMask, NSWindowTitleVisibility};
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(mtm).windows() {
        let mask = window.styleMask();
        if mask.contains(NSWindowStyleMask::Titled) {
            window.setStyleMask(mask | NSWindowStyleMask::FullSizeContentView);
            window.setTitlebarAppearsTransparent(true);
            window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn extend_under_title_bar() {}

/// Shows the blurred desktop behind the pages, or takes it away. This is the plain blur of macOS:
/// its Liquid Glass (`SystemGlass` in eayui) costs the GPU two to three times as much for a whole
/// window, also when nothing moves.
#[cfg(target_os = "macos")]
fn blur_desktop(on: bool, dark: bool, blur: GlassBlur) {
    use objc2::{MainThreadMarker, rc::Retained};
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSApplication, NSAutoresizingMaskOptions, NSVisualEffectBlendingMode,
        NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
        NSWindowStyleMask,
    };
    use std::cell::RefCell;
    /// On, dark and the material.
    type Look = (bool, bool, GlassBlur);
    thread_local! {
        /// The view, and what it shows.
        static BLUR: RefCell<Option<(Retained<NSVisualEffectView>, Look)>> =
            const { RefCell::new(None) };
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    BLUR.with_borrow_mut(|pane| {
        if pane.is_none() && on {
            let windows = NSApplication::sharedApplication(mtm).windows();
            let content = windows
                .iter()
                .find(|w| w.styleMask().contains(NSWindowStyleMask::Titled))
                .and_then(|w| w.contentView());
            // SAFETY: the parent of the content view lives as long as the window.
            let frame = content.as_ref().and_then(|c| unsafe { c.superview() });
            let (Some(content), Some(frame)) = (content, frame) else {
                return;
            };
            let view = NSVisualEffectView::new(mtm);
            view.setFrame(frame.bounds());
            view.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            view.setState(NSVisualEffectState::Active);
            frame.addSubview_positioned_relativeTo(
                &view,
                NSWindowOrderingMode::Below,
                Some(&content),
            );
            // Not `dark` yet, so the look is set below.
            *pane = Some((view, (on, !dark, blur)));
        }
        if let Some((view, shown)) = pane
            && *shown != (on, dark, blur)
        {
            // SAFETY: names that AppKit exports.
            let name = unsafe {
                if dark {
                    NSAppearanceNameDarkAqua
                } else {
                    NSAppearanceNameAqua
                }
            };
            view.setAppearance(NSAppearance::appearanceNamed(name).as_deref());
            view.setMaterial(match blur {
                GlassBlur::Vivid => NSVisualEffectMaterial::HUDWindow,
                GlassBlur::Soft => NSVisualEffectMaterial::Popover,
                GlassBlur::Frosted => NSVisualEffectMaterial::UnderWindowBackground,
            });
            view.setHidden(!on);
            *shown = (on, dark, blur);
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn blur_desktop(_on: bool, _dark: bool, _blur: GlassBlur) {}
