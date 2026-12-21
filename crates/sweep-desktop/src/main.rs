//! eay-sweep desktop app: scan a folder, see where the space went, trash regenerable junk.
// No console window behind the app in Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod prefs;
mod view;
mod worker;

use eayui_core::app::{EayApp, run_app};
use eayui_core::{ActionId, ColorRole, EayTheme, NodeId, Rgba, UiArena};
use prefs::{Preferences, TOAST_DURATION_CHOICES};

#[cfg(target_os = "macos")]
const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/eay-sweep-mark-256.png");
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sweep_application::ports::ScannedFile;
use sweep_application::use_cases::clean_junk::TrashItem;
use sweep_application::use_cases::filter_files::{AgeFilter, FileFilter, SizeFilter};
use sweep_domain::entities::backup::{BackupMode, BackupTarget};
use sweep_domain::entities::clutter::ClutterKind;
use sweep_domain::entities::dev_deep::DeepCategory;
use sweep_domain::entities::duplicates::{DuplicateReport, KeepRule, keeps_a_copy, smart_select};
use sweep_domain::entities::file_index::{ExplorerSort, IndexEntry, SearchQuery};
use sweep_domain::entities::repo::RepoAgeFilter;
use sweep_domain::entities::rules::{AutomationRule, RuleAction};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::file_kind::FileCategory;
use sweep_domain::services::junk::JunkKind;
use sweep_infrastructure::clutter::reveal_in_file_manager;
use sweep_infrastructure::drives::{Drive, list_drives};
use sweep_infrastructure::history_repo::JsonHistoryRepo;
use uuid::Uuid;
use winit::keyboard::{ModifiersState, NamedKey};
use worker::{
    AppsState, ClutterState, DeepState, DupState, FilesState, IndexState, PlanState, ReposState,
    RootState, SystemState, Worker,
};

/// Typed message wrapper for `eayui 0.21.0` so existing numeric `ACT_*` IDs
/// stay compact and collide-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SweepMsg(pub u64);
impl eayui_core::Message for SweepMsg {}

/// Convert a numeric action ID into a typed `SweepMsg`.
#[inline]
pub const fn msg(id: u64) -> SweepMsg {
    SweepMsg(id)
}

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
pub const ACT_PAGE_BASE: ActionId = 700;
pub const ACT_REPOS_SCAN: ActionId = 720;
pub const ACT_REPO_SELECT_DORMANT: ActionId = 721;
pub const ACT_REPO_TRASH_OPEN: ActionId = 722;
pub const ACT_REPO_TRASH_CANCEL: ActionId = 723;
pub const ACT_REPO_TRASH_CONFIRM: ActionId = 724;
pub const ACT_APPS_SCAN: ActionId = 725;
pub const ACT_APP_REMOVE_CANCEL: ActionId = 726;
pub const ACT_APP_REMOVE_CONFIRM: ActionId = 727;
pub const ACT_PLAN_LOCAL: ActionId = 728;
pub const ACT_PLAN_AI: ActionId = 729;
pub const ACT_PLAN_CLEAR: ActionId = 730;
pub const ACT_PLAN_APPLY: ActionId = 731;
pub const ACT_RULES_PREVIEW: ActionId = 732;
pub const ACT_REPO_FILTER_BASE: ActionId = 740;
pub const ACT_RULE_TOGGLE_BASE: ActionId = 750;
pub const ACT_PALETTE_OPEN: ActionId = 800;
pub const ACT_PALETTE_CLOSE: ActionId = 801;
pub const ACT_THEME_TOGGLE: ActionId = 802;
pub const ACT_CHART_MODE_BASE: ActionId = 810;
pub const ACT_AI_HEALTH_CHECK: ActionId = 820;
pub const ACT_AI_PRESET_BASE: ActionId = 825;
pub const ACT_SYS_REFRESH: ActionId = 830;
pub const ACT_SYS_DEV_ONLY: ActionId = 831;
pub const ACT_SYS_KILL_CANCEL: ActionId = 832;
pub const ACT_SYS_KILL_CONFIRM: ActionId = 833;
pub const ACT_DEEP_SCAN: ActionId = 840;
pub const ACT_DEEP_CAT_BASE: ActionId = 841;
pub const ACT_DEEP_TRASH_OPEN: ActionId = 846;
pub const ACT_DEEP_TRASH_CANCEL: ActionId = 847;
pub const ACT_DEEP_TRASH_CONFIRM: ActionId = 848;
pub const ACT_DEEP_DOCKER_PRUNE_OPEN: ActionId = 849;
pub const ACT_DEEP_DOCKER_PRUNE_CANCEL: ActionId = 850;
pub const ACT_DEEP_DOCKER_PRUNE_CONFIRM: ActionId = 851;
pub const ACT_CLUTTER_SCAN: ActionId = 860;
pub const ACT_CLUTTER_KIND_BASE: ActionId = 861;
pub const ACT_CLUTTER_SELECT_ALL: ActionId = 866;
pub const ACT_CLUTTER_CLEAR: ActionId = 867;
pub const ACT_CLUTTER_TRASH_OPEN: ActionId = 868;
pub const ACT_CLUTTER_TRASH_CANCEL: ActionId = 869;
pub const ACT_CLUTTER_TRASH_CONFIRM: ActionId = 870;
pub const ACT_RULE_AGE_BASE: ActionId = 880;
pub const ACT_RULE_ACTION_BASE: ActionId = 885;
pub const ACT_RULE_ADD: ActionId = 890;
pub const ACT_RULE_AUTO_TOGGLE: ActionId = 892;
pub const ACT_RULE_DELETE_BASE: ActionId = 900;
pub const ACT_INDEX_REFRESH: ActionId = 910;
pub const ACT_INDEX_CANCEL: ActionId = 911;
pub const ACT_EXPLORER_UP: ActionId = 912;
pub const ACT_EXPLORER_SORT_BASE: ActionId = 915;
pub const ACT_EXPLORER_OPEN_DIR: ActionId = 920;
pub const ACT_EXPLORER_REVEAL: ActionId = 921;
pub const ACT_EXPLORER_COPY_PATH: ActionId = 922;
pub const ACT_EXPLORER_SCAN_HERE: ActionId = 923;
pub const ACT_EXPLORER_TRASH_OPEN: ActionId = 924;
pub const ACT_EXPLORER_TRASH_CANCEL: ActionId = 925;
pub const ACT_EXPLORER_TRASH_CONFIRM: ActionId = 926;
pub const ACT_EXPLORER_OPEN_FILE: ActionId = 927;
pub const ACT_EXPLORER_CLEAR_QUERY: ActionId = 928;
pub const ACT_FILES_CLEAR_QUERY: ActionId = 929;
pub const ACT_CANCEL_ALL_JOBS: ActionId = 930;
pub const ACT_MAP_OPEN_EXPLORER: ActionId = 931;
pub const ACT_UPDATE_CHECK: ActionId = 940;
pub const ACT_UPDATE_DOWNLOAD: ActionId = 941;
pub const ACT_UPDATE_INSTALL: ActionId = 942;
pub const ACT_UPDATE_OPEN_URL: ActionId = 943;
pub const ACT_UPDATE_DISMISS: ActionId = 944;
pub const ACT_PREF_NOTIFY_SCAN: ActionId = 950;
pub const ACT_PREF_NOTIFY_CLEAN: ActionId = 951;
pub const ACT_PREF_AUTO_UPDATE: ActionId = 952;
pub const ACT_PREF_TOAST_BASE: ActionId = 955;
pub const ACT_BACKUP_MODE_COPY: ActionId = 960;
pub const ACT_BACKUP_MODE_OFFLOAD: ActionId = 961;
pub const ACT_BACKUP_COMPRESS_TOGGLE: ActionId = 962;
pub const ACT_BACKUP_RUN_ROOT: ActionId = 963;
pub const ACT_BACKUP_ADD_TARGET: ActionId = 964;
pub const ACT_BACKUP_KIND_BASE: ActionId = 965;
pub const ACT_EXPLORER_BACKUP: ActionId = 970;
pub const ACT_EXPLORER_OFFLOAD: ActionId = 971;
pub const ACT_BACKUP_SELECT_BASE: ActionId = 980;
pub const ACT_BACKUP_TEST_BASE: ActionId = 1_100;
pub const ACT_BACKUP_DELETE_BASE: ActionId = 1_200;
pub const ACT_BACKUP_RESTORE_BASE: ActionId = 1_300;

pub const FIELD_PALETTE: u64 = 1;
pub const FIELD_REPO_SEARCH: u64 = 2;
pub const FIELD_APP_SEARCH: u64 = 3;
pub const FIELD_AI_PROMPT: u64 = 4;
pub const FIELD_SYS_SEARCH: u64 = 5;
pub const FIELD_RULE_NAME: u64 = 6;
pub const FIELD_RULE_EXTS: u64 = 7;
pub const FIELD_FILES_SEARCH: u64 = 8;
pub const FIELD_EXPLORER_SEARCH: u64 = 9;
pub const FIELD_BACKUP_NAME: u64 = 10;
pub const FIELD_BACKUP_LOCAL_PATH: u64 = 11;
pub const FIELD_BACKUP_S3_ENDPOINT: u64 = 12;
pub const FIELD_BACKUP_S3_REGION: u64 = 13;
pub const FIELD_BACKUP_S3_BUCKET: u64 = 14;
pub const FIELD_BACKUP_S3_PREFIX: u64 = 15;
pub const FIELD_BACKUP_S3_ACCESS_KEY: u64 = 16;
pub const FIELD_BACKUP_S3_SECRET_KEY: u64 = 17;
pub const FIELD_BACKUP_DAV_URL: u64 = 18;
pub const FIELD_BACKUP_DAV_USER: u64 = 19;
pub const FIELD_BACKUP_DAV_PASS: u64 = 20;
pub const FIELD_BACKUP_RCLONE_REMOTE: u64 = 21;
pub const FIELD_BACKUP_RCLONE_PATH: u64 = 22;

pub const AI_PRESETS: [(&str, &str); 3] = [
    (
        "Group by type",
        "Organize loose top-level files cleanly into category subfolders (Documents, Images, Archives, Code, Installers).",
    ),
    (
        "Clean stale installers",
        "Flag installer files (.dmg, .pkg, .exe, .msi, .deb) older than 30 days for Trash and keep recent ones.",
    ),
    (
        "Archive old docs",
        "Group old PDF, Office, and CSV documents into Documents/ without deleting anything.",
    ),
];

pub const RULE_AGE_CHOICES: [u64; 4] = [7, 30, 60, 90];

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
    rule_auto_check: bool,
    rule_last_auto_check: Option<Instant>,
    chart_mode: FileChartMode,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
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
    notice_seen_at: Option<(u64, Instant)>,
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
        let explorer_dir = root.clone();
        let prefs = Preferences::load(prefs_file().as_deref());
        let mut app = Self {
            theme: brand_theme(true),
            dark_mode: true,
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
            rule_auto_check: false,
            rule_last_auto_check: None,
            chart_mode: FileChartMode::Donut,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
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
            notice_seen_at: None,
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
            dismissed_notice: 0,
        };
        app.worker
            .set_notification_prefs(app.prefs.notify_on_scan, app.prefs.notify_on_clean);
        app.worker
            .init_rules(rules_file().as_deref(), home.as_deref());
        app.worker.init_index_cache(index_cache_file().as_deref());
        app.worker.init_backup(
            backup_targets_file().as_deref(),
            backup_history_file().as_deref(),
        );
        app.backup_active_target = app.worker.backup_targets().first().map(|t| t.id);
        // Quietly check GitHub Releases for a newer version on startup (if enabled).
        if app.prefs.auto_check_updates {
            app.worker.check_for_updates(false);
        }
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
            self.clutter_selected.clear();
            self.clutter_confirm_open = false;
            self.explorer_dir = root.clone();
            self.explorer_selected = None;
            self.explorer_confirm_open = false;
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
    /// Returns `(matches, from_full_index)`. When `files_query` is non-empty and the
    /// folder index is ready, searches ALL indexed files (even < 10 MB) and still
    /// applies the active size/age/type filters.
    pub(crate) fn file_matches_with_source(&self) -> (Vec<ScannedFile>, bool) {
        let now = chrono::Utc::now().timestamp();
        let query = self.files_query.trim();
        if !query.is_empty()
            && let Some(idx) = self.worker.index_covering(&self.root)
        {
            let candidates: Vec<ScannedFile> = idx
                .search_files(query, 500)
                .into_iter()
                .map(|e| ScannedFile {
                    path: e.path.clone(),
                    size: e.size,
                    modified_unix: e.modified_unix,
                    is_dir: false,
                })
                .collect();
            let filtered = self
                .file_filter
                .apply(&candidates, now)
                .into_iter()
                .cloned()
                .collect();
            return (filtered, true);
        }
        let FilesState::Ready(files) = self.worker.files_state(&self.root) else {
            return (Vec::new(), false);
        };
        let mut out: Vec<ScannedFile> = self
            .file_filter
            .apply(&files, now)
            .into_iter()
            .cloned()
            .collect();
        if !query.is_empty() {
            let q = SearchQuery::parse(query);
            out.retain(|f| {
                q.matches(&IndexEntry::new(
                    f.path.clone(),
                    f.size,
                    f.modified_unix,
                    false,
                    0,
                ))
            });
        }
        (out, false)
    }

    pub(crate) fn file_matches(&self) -> Vec<ScannedFile> {
        self.file_matches_with_source().0
    }

    pub(crate) fn palette_file_hits(&self) -> Vec<IndexEntry> {
        let q = self.palette_query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let Some(idx) = self.worker.index_covering(&self.root) else {
            return Vec::new();
        };
        idx.search(q, 15).into_iter().cloned().collect()
    }

    pub(crate) fn explorer_entries(&self) -> Vec<IndexEntry> {
        let Some(idx) = self
            .worker
            .index_covering(&self.explorer_dir)
            .or_else(|| self.worker.index_covering(&self.root))
        else {
            return Vec::new();
        };
        let q = self.explorer_query.trim();
        if !q.is_empty() {
            idx.search(q, 500).into_iter().cloned().collect()
        } else {
            idx.children_of(&self.explorer_dir, self.explorer_sort)
                .into_iter()
                .cloned()
                .collect()
        }
    }

    pub(crate) fn explorer_selected_entry(&self) -> Option<IndexEntry> {
        let target = self.explorer_selected.as_ref()?;
        let idx = self
            .worker
            .index_covering(&self.explorer_dir)
            .or_else(|| self.worker.index_covering(&self.root))?;
        idx.entry(target).cloned()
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

    pub(crate) fn pending_app_removal(&self) -> Option<(String, Vec<TrashItem>)> {
        let idx = self.app_confirm_idx?;
        let AppsState::Ready(apps) = self.worker.apps_state() else {
            return None;
        };
        let app = apps.get(idx)?;
        let mut items = vec![TrashItem {
            path: app.app_path.clone(),
            bytes: app.app_bytes,
            reason: format!("Uninstalled app {}", app.name),
        }];
        for leftover in &app.leftovers {
            items.push(TrashItem {
                path: leftover.path.clone(),
                bytes: leftover.bytes,
                reason: format!("Leftover ({}) for {}", leftover.kind, app.name),
            });
        }
        Some((app.name.clone(), items))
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
    type Msg = SweepMsg;

    fn update(&mut self, msg: Self::Msg) {
        self.on_action(msg.0);
    }

    fn title(&self) -> &str {
        "eay-sweep"
    }

    fn theme(&self) -> &EayTheme {
        &self.theme
    }

    fn on_system_theme(&mut self, dark: bool) {
        self.dark_mode = dark;
        self.theme = brand_theme(dark);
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
            FIELD_FILES_SEARCH => {
                self.files_query = text.to_string();
                let scanning_root = matches!(
                    self.worker.state(&self.root),
                    RootState::Scanning { .. }
                        | RootState::Ready {
                            rescanning: Some(_),
                            ..
                        }
                );
                if !scanning_root
                    && !self.files_query.trim().is_empty()
                    && matches!(self.worker.index_state(&self.root), IndexState::Idle)
                {
                    self.worker.index_folder(self.root.clone(), false);
                }
            }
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

    fn on_frame(&mut self, _arena: &mut UiArena, _animated_theme: &EayTheme) {
        if !self.dock_icon_set {
            self.dock_icon_set = true;
            set_macos_dock_icon();
        }
        // Auto-dismiss toast notifications after the configured delay.
        if let Some(n) = self
            .worker
            .notice()
            .filter(|n| n.id > self.dismissed_notice)
        {
            let now = Instant::now();
            match self.notice_seen_at {
                Some((seen_id, seen_at)) if seen_id == n.id => {
                    if self.prefs.toast_secs > 0
                        && now.duration_since(seen_at) >= Duration::from_secs(self.prefs.toast_secs)
                    {
                        self.dismissed_notice = n.id;
                        self.notice_seen_at = None;
                    }
                }
                _ => {
                    self.notice_seen_at = Some((n.id, now));
                }
            }
        }
        if self.rule_auto_check {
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

impl SweepApp {
    fn on_action(&mut self, action: ActionId) {
        let index = |base: ActionId| (action - base) as usize;
        if self.drives_at.elapsed() > DRIVES_TTL {
            self.drives = list_drives();
            self.drives_at = Instant::now();
        }
        match action {
            ACT_SCAN => self.rescan(),
            ACT_PALETTE_OPEN => {
                self.palette_open = true;
                self.palette_query.clear();
                self.palette_selected = 0;
                // Only warm the file index when no disk scan is competing on this root.
                let scanning_root = matches!(
                    self.worker.state(&self.root),
                    RootState::Scanning { .. }
                        | RootState::Ready {
                            rescanning: Some(_),
                            ..
                        }
                );
                if !scanning_root
                    && matches!(self.worker.index_state(&self.root), IndexState::Idle)
                    && self.worker.index_covering(&self.root).is_none()
                {
                    self.worker.index_folder(self.root.clone(), false);
                }
            }
            ACT_PALETTE_CLOSE => {
                self.palette_open = false;
                self.palette_query.clear();
            }
            ACT_THEME_TOGGLE => {
                self.dark_mode = !self.dark_mode;
                self.theme = brand_theme(self.dark_mode);
            }
            a if (ACT_CHART_MODE_BASE..ACT_CHART_MODE_BASE + 4).contains(&a) => {
                if let Some(&mode) = FileChartMode::ALL.get(index(ACT_CHART_MODE_BASE)) {
                    self.chart_mode = mode;
                }
            }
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
                } else if self.page == PAGE_ORGANIZE && self.worker.ai_health().is_none() {
                    self.worker.check_ai_health();
                } else if self.page == PAGE_SYSTEM
                    && matches!(self.worker.system_state(), SystemState::Idle)
                {
                    self.worker.scan_system();
                } else if self.page == PAGE_DEV_DEEP
                    && matches!(self.worker.deep_state(), DeepState::Idle)
                {
                    self.worker.scan_deep_dev();
                } else if self.page == PAGE_EXPLORER {
                    if !self.explorer_dir.starts_with(&self.root) {
                        self.explorer_dir = self.root.clone();
                    }
                    if self.worker.index_covering(&self.explorer_dir).is_none() {
                        self.worker.index_folder(self.root.clone(), false);
                    }
                }
            }
            ACT_REPOS_SCAN => {
                self.repo_selected.clear();
                self.worker.scan_repos(self.root.clone());
            }
            ACT_REPO_SELECT_DORMANT => {
                if let ReposState::Ready(repos) = self.worker.repos_state() {
                    self.repo_selected = repos
                        .iter()
                        .filter(|r| r.idle_days >= 30 && !r.artifacts.is_empty())
                        .map(|r| r.path.clone())
                        .collect();
                }
            }
            ACT_REPO_TRASH_OPEN => self.repo_confirm_open = !self.repo_selected.is_empty(),
            ACT_REPO_TRASH_CANCEL => self.repo_confirm_open = false,
            ACT_REPO_TRASH_CONFIRM => {
                self.repo_confirm_open = false;
                let items = self.selected_repo_artifacts();
                self.repo_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                }
            }
            a if (ACT_REPO_FILTER_BASE..ACT_REPO_FILTER_BASE + 4).contains(&a) => {
                if let Some(&f) = RepoAgeFilter::ALL.get(index(ACT_REPO_FILTER_BASE)) {
                    self.repo_age_filter = f;
                }
            }
            ACT_APPS_SCAN => {
                self.app_confirm_idx = None;
                self.worker.scan_apps();
            }
            ACT_APP_REMOVE_CANCEL => self.app_confirm_idx = None,
            ACT_APP_REMOVE_CONFIRM => {
                if let Some((_name, items)) = self.pending_app_removal() {
                    self.app_confirm_idx = None;
                    self.worker.clean(self.root.clone(), items, "item");
                    self.worker.scan_apps();
                }
            }
            ACT_PLAN_LOCAL => {
                self.plan_excluded.clear();
                self.worker.draft_local_plan(self.root.clone());
            }
            ACT_PLAN_AI => {
                self.plan_excluded.clear();
                let prompt = if self.ai_prompt.trim().is_empty() {
                    AI_PRESETS[0].1.to_string()
                } else {
                    self.ai_prompt.trim().to_string()
                };
                self.worker.draft_ai_plan(self.root.clone(), prompt);
            }
            ACT_AI_HEALTH_CHECK => self.worker.check_ai_health(),
            a if (ACT_AI_PRESET_BASE..ACT_AI_PRESET_BASE + AI_PRESETS.len() as u64)
                .contains(&a) =>
            {
                if let Some(&(_, preset)) = AI_PRESETS.get(index(ACT_AI_PRESET_BASE)) {
                    self.ai_prompt = preset.to_string();
                }
            }
            ACT_SYS_REFRESH => self.worker.scan_system(),
            ACT_SYS_DEV_ONLY => self.sys_dev_only = !self.sys_dev_only,
            ACT_SYS_KILL_CANCEL => self.sys_kill_confirm = None,
            ACT_SYS_KILL_CONFIRM => {
                if let Some((pid, _)) = self.sys_kill_confirm.take() {
                    self.worker.kill_process(pid);
                }
            }
            ACT_DEEP_SCAN => {
                self.deep_selected.clear();
                self.worker.scan_deep_dev();
            }
            a if (ACT_DEEP_CAT_BASE..ACT_DEEP_CAT_BASE + 5).contains(&a) => {
                let i = index(ACT_DEEP_CAT_BASE);
                self.deep_cat_filter = if i == 0 {
                    None
                } else {
                    DeepCategory::ALL.get(i - 1).copied()
                };
            }
            ACT_DEEP_TRASH_OPEN => self.deep_confirm_open = !self.deep_selected.is_empty(),
            ACT_DEEP_TRASH_CANCEL => self.deep_confirm_open = false,
            ACT_DEEP_TRASH_CONFIRM => {
                self.deep_confirm_open = false;
                let items = self.selected_deep_items();
                self.deep_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                    self.worker.scan_deep_dev();
                }
            }
            ACT_DEEP_DOCKER_PRUNE_OPEN => self.docker_prune_confirm_open = true,
            ACT_DEEP_DOCKER_PRUNE_CANCEL => self.docker_prune_confirm_open = false,
            ACT_DEEP_DOCKER_PRUNE_CONFIRM => {
                self.docker_prune_confirm_open = false;
                self.worker.prune_docker();
            }
            ACT_CLUTTER_SCAN => {
                self.clutter_selected.clear();
                self.worker.scan_clutter(self.root.clone());
            }
            a if (ACT_CLUTTER_KIND_BASE..ACT_CLUTTER_KIND_BASE + 5).contains(&a) => {
                let i = index(ACT_CLUTTER_KIND_BASE);
                self.clutter_filter = if i == 0 {
                    None
                } else {
                    ClutterKind::ALL.get(i - 1).copied()
                };
            }
            ACT_CLUTTER_SELECT_ALL => {
                if let ClutterState::Ready(items) = self.worker.clutter_state() {
                    self.clutter_selected = items
                        .iter()
                        .filter(|i| self.clutter_filter.is_none_or(|k| k == i.kind))
                        .map(|i| i.path.clone())
                        .collect();
                }
            }
            ACT_CLUTTER_CLEAR => self.clutter_selected.clear(),
            ACT_CLUTTER_TRASH_OPEN => self.clutter_confirm_open = !self.clutter_selected.is_empty(),
            ACT_CLUTTER_TRASH_CANCEL => self.clutter_confirm_open = false,
            ACT_CLUTTER_TRASH_CONFIRM => {
                self.clutter_confirm_open = false;
                let items = self.selected_clutter_items();
                let paths = self.clutter_selected.clone();
                self.clutter_selected.clear();
                if !items.is_empty() {
                    self.worker.prune_clutter(&paths);
                    self.worker.clean(self.root.clone(), items, "item");
                }
            }
            a if (ACT_RULE_AGE_BASE..ACT_RULE_AGE_BASE + 4).contains(&a) => {
                if let Some(&days) = RULE_AGE_CHOICES.get(index(ACT_RULE_AGE_BASE)) {
                    self.rule_age_days = days;
                }
            }
            a if (ACT_RULE_ACTION_BASE..ACT_RULE_ACTION_BASE + 2).contains(&a) => {
                self.rule_action = if index(ACT_RULE_ACTION_BASE) == 0 {
                    RuleAction::Trash
                } else {
                    RuleAction::ArchiveCategory
                };
            }
            ACT_RULE_ADD => {
                let name = self.rule_name.trim().to_string();
                let exts: Vec<String> = self
                    .rule_exts
                    .split(',')
                    .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                let final_name = if name.is_empty() {
                    let ext_label = if exts.is_empty() {
                        "all files".to_string()
                    } else {
                        exts.join(", ")
                    };
                    format!("{} ({}d+)", ext_label, self.rule_age_days)
                } else {
                    name
                };
                let rule = AutomationRule {
                    id: Uuid::new_v4(),
                    name: final_name,
                    enabled: true,
                    folder: self.root.clone(),
                    extensions: exts,
                    older_than_days: self.rule_age_days,
                    min_size_mb: 0,
                    action: self.rule_action,
                };
                self.rule_name.clear();
                self.worker.add_rule(rule, rules_file().as_deref());
                if self.rule_auto_check {
                    self.worker.count_rule_matches();
                }
            }
            ACT_RULE_AUTO_TOGGLE => {
                self.rule_auto_check = !self.rule_auto_check;
                if self.rule_auto_check {
                    self.rule_last_auto_check = Some(Instant::now());
                    self.worker.count_rule_matches();
                }
            }
            a if (ACT_RULE_DELETE_BASE..ACT_RULE_DELETE_BASE + 100).contains(&a) => {
                self.worker
                    .delete_rule(index(ACT_RULE_DELETE_BASE), rules_file().as_deref());
                if self.rule_auto_check {
                    self.worker.count_rule_matches();
                }
            }
            ACT_PLAN_CLEAR => {
                self.plan_excluded.clear();
                self.worker.clear_plan();
            }
            ACT_PLAN_APPLY => {
                if let PlanState::Ready(plan) = self.worker.plan_state() {
                    let steps: Vec<_> = plan
                        .steps
                        .iter()
                        .filter(|s| !self.plan_excluded.contains(&s.step_id))
                        .cloned()
                        .collect();
                    self.plan_excluded.clear();
                    self.worker.apply_plan(self.root.clone(), steps);
                }
            }
            ACT_RULES_PREVIEW => {
                self.plan_excluded.clear();
                self.page = PAGE_ORGANIZE;
                self.worker.preview_rules();
            }
            a if (ACT_RULE_TOGGLE_BASE..ACT_RULE_TOGGLE_BASE + 50).contains(&a) => {
                self.worker
                    .toggle_rule(index(ACT_RULE_TOGGLE_BASE), rules_file().as_deref());
            }
            ACT_UPDATE_CHECK => self.worker.check_for_updates(true),
            ACT_UPDATE_DOWNLOAD => {
                if let sweep_domain::entities::updater::UpdateStatus::Available(info) =
                    self.worker.update_status()
                {
                    self.worker.download_update(info);
                }
            }
            ACT_UPDATE_INSTALL => {
                if let sweep_domain::entities::updater::UpdateStatus::ReadyToInstall {
                    info,
                    path,
                } = self.worker.update_status()
                {
                    self.worker.apply_update(info, path);
                }
            }
            ACT_UPDATE_OPEN_URL => {
                let url = match self.worker.update_status() {
                    sweep_domain::entities::updater::UpdateStatus::Available(i)
                    | sweep_domain::entities::updater::UpdateStatus::Downloading(i)
                    | sweep_domain::entities::updater::UpdateStatus::ReadyToInstall {
                        info: i,
                        ..
                    } => i.html_url,
                    _ => "https://github.com/Eay-Core/eay-sweep/releases/latest".into(),
                };
                if let Err(e) = open_path(Path::new(&url)) {
                    self.worker.notify("Could not open browser", e, false);
                }
            }
            ACT_UPDATE_DISMISS => self.worker.dismiss_update_banner(),
            ACT_BACKUP_MODE_COPY => self.backup_mode = BackupMode::Copy,
            ACT_BACKUP_MODE_OFFLOAD => self.backup_mode = BackupMode::Offload,
            ACT_BACKUP_COMPRESS_TOGGLE => self.backup_compress = !self.backup_compress,
            a if (ACT_BACKUP_KIND_BASE..ACT_BACKUP_KIND_BASE + 4).contains(&a) => {
                if let Some(&k) = view::backup::TargetFormKind::ALL.get(index(ACT_BACKUP_KIND_BASE))
                {
                    self.backup_form_kind = k;
                }
            }
            ACT_BACKUP_ADD_TARGET => {
                let target = match self.backup_form_kind {
                    view::backup::TargetFormKind::Local => {
                        let p = self.backup_local_path.trim();
                        if p.is_empty() {
                            None
                        } else {
                            Some(BackupTarget::LocalFolder {
                                path: PathBuf::from(p),
                            })
                        }
                    }
                    view::backup::TargetFormKind::S3 => {
                        if self.backup_s3_endpoint.trim().is_empty()
                            || self.backup_s3_bucket.trim().is_empty()
                        {
                            None
                        } else {
                            Some(BackupTarget::S3Compatible {
                                endpoint: self.backup_s3_endpoint.trim().to_string(),
                                region: self.backup_s3_region.trim().to_string(),
                                bucket: self.backup_s3_bucket.trim().to_string(),
                                prefix: self.backup_s3_prefix.trim().to_string(),
                                access_key: self.backup_s3_access_key.trim().to_string(),
                                secret_key: self.backup_s3_secret_key.trim().to_string(),
                            })
                        }
                    }
                    view::backup::TargetFormKind::WebDav => {
                        if self.backup_dav_url.trim().is_empty() {
                            None
                        } else {
                            Some(BackupTarget::WebDav {
                                url: self.backup_dav_url.trim().to_string(),
                                username: self.backup_dav_user.trim().to_string(),
                                password: self.backup_dav_pass.clone(),
                            })
                        }
                    }
                    view::backup::TargetFormKind::Rclone => {
                        if self.backup_rclone_remote.trim().is_empty() {
                            None
                        } else {
                            Some(BackupTarget::Rclone {
                                remote: self.backup_rclone_remote.trim().to_string(),
                                path: self.backup_rclone_path.trim().to_string(),
                            })
                        }
                    }
                };
                if let Some(target) = target {
                    let name = if self.backup_name.trim().is_empty() {
                        target.kind_label().to_string()
                    } else {
                        self.backup_name.trim().to_string()
                    };
                    let id = self.worker.add_backup_target(name, target);
                    self.backup_active_target = Some(id);
                    self.backup_name.clear();
                    self.worker.notify(
                        "Target added",
                        "Backup target saved and selected.".into(),
                        true,
                    );
                } else {
                    self.worker.notify(
                        "Missing fields",
                        "Fill in the required destination details first.".into(),
                        false,
                    );
                }
            }
            ACT_BACKUP_RUN_ROOT => {
                if let Some(id) = self.backup_active_target {
                    self.worker.start_backup(
                        id,
                        self.root.clone(),
                        self.backup_mode,
                        self.backup_compress,
                    );
                }
            }
            ACT_EXPLORER_BACKUP | ACT_EXPLORER_OFFLOAD => {
                let mode = if action == ACT_EXPLORER_OFFLOAD {
                    BackupMode::Offload
                } else {
                    BackupMode::Copy
                };
                if let Some(id) = self.backup_active_target {
                    if let Some(entry) = self.explorer_selected_entry() {
                        self.worker
                            .start_backup(id, entry.path, mode, self.backup_compress);
                    }
                } else {
                    self.page = PAGE_BACKUP;
                    self.worker.notify(
                        "Configure a target first",
                        "Add a local drive, S3 bucket, WebDAV, or rclone remote.".into(),
                        false,
                    );
                }
            }
            a if (ACT_BACKUP_SELECT_BASE..ACT_BACKUP_TEST_BASE).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_SELECT_BASE))
                {
                    self.backup_active_target = Some(t.id);
                }
            }
            a if (ACT_BACKUP_TEST_BASE..ACT_BACKUP_DELETE_BASE).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_TEST_BASE))
                {
                    self.worker.test_backup_target(t.target.clone());
                }
            }
            a if (ACT_BACKUP_DELETE_BASE..ACT_BACKUP_RESTORE_BASE).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_DELETE_BASE))
                {
                    if self.backup_active_target == Some(t.id) {
                        self.backup_active_target = None;
                    }
                    self.worker.remove_backup_target(t.id);
                }
            }
            a if (ACT_BACKUP_RESTORE_BASE..ACT_BACKUP_RESTORE_BASE + 500).contains(&a) => {
                if let Some(rec) = self
                    .worker
                    .backup_history()
                    .get(index(ACT_BACKUP_RESTORE_BASE))
                {
                    self.worker.restore_backup(rec.id);
                }
            }
            ACT_PREF_NOTIFY_SCAN => {
                self.prefs.notify_on_scan = !self.prefs.notify_on_scan;
                self.worker
                    .set_notification_prefs(self.prefs.notify_on_scan, self.prefs.notify_on_clean);
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_PREF_NOTIFY_CLEAN => {
                self.prefs.notify_on_clean = !self.prefs.notify_on_clean;
                self.worker
                    .set_notification_prefs(self.prefs.notify_on_scan, self.prefs.notify_on_clean);
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_PREF_AUTO_UPDATE => {
                self.prefs.auto_check_updates = !self.prefs.auto_check_updates;
                self.prefs.save(prefs_file().as_deref());
            }
            a if (ACT_PREF_TOAST_BASE..ACT_PREF_TOAST_BASE + 4).contains(&a) => {
                if let Some(&secs) = TOAST_DURATION_CHOICES.get(index(ACT_PREF_TOAST_BASE)) {
                    self.prefs.toast_secs = secs;
                    self.prefs.save(prefs_file().as_deref());
                }
            }
            ACT_CANCEL_ALL_JOBS => {
                self.worker.cancel_all();
                self.worker.notify(
                    "Cancelled",
                    "Stopped all running scans and index jobs.".into(),
                    true,
                );
            }
            ACT_MAP_OPEN_EXPLORER => {
                self.explorer_dir = self.root.clone();
                self.explorer_selected = None;
                self.explorer_query.clear();
                self.page = PAGE_EXPLORER;
                if self.worker.index_covering(&self.root).is_none() {
                    self.worker.index_folder(self.root.clone(), false);
                }
            }
            ACT_INDEX_REFRESH => {
                self.worker.index_folder(self.root.clone(), true);
            }
            ACT_INDEX_CANCEL => self.worker.cancel_index(&self.root),
            ACT_FILES_CLEAR_QUERY => self.files_query.clear(),
            ACT_EXPLORER_CLEAR_QUERY => self.explorer_query.clear(),
            ACT_EXPLORER_UP => {
                if let Some(parent) = self.explorer_dir.parent().map(Path::to_path_buf) {
                    self.explorer_dir = parent;
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            a if (ACT_EXPLORER_SORT_BASE..ACT_EXPLORER_SORT_BASE + 3).contains(&a) => {
                if let Some(&s) = ExplorerSort::ALL.get(index(ACT_EXPLORER_SORT_BASE)) {
                    self.explorer_sort = s;
                }
            }
            ACT_EXPLORER_OPEN_DIR => {
                if let Some(entry) = self.explorer_selected_entry()
                    && entry.is_dir
                {
                    self.explorer_dir = entry.path;
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            ACT_EXPLORER_OPEN_FILE => {
                if let Some(entry) = self.explorer_selected_entry()
                    && let Err(e) = open_path(&entry.path)
                {
                    self.worker.notify("Could not open", e, false);
                }
            }
            ACT_EXPLORER_REVEAL => {
                if let Some(entry) = self.explorer_selected_entry()
                    && let Err(e) = reveal_in_file_manager(&entry.path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            ACT_EXPLORER_COPY_PATH => {
                if let Some(entry) = self.explorer_selected_entry() {
                    let s = entry.path.display().to_string();
                    match copy_to_clipboard(&s) {
                        Ok(()) => self.worker.notify("Path copied", s, true),
                        Err(e) => self.worker.notify("Copy failed", e, false),
                    }
                }
            }
            ACT_EXPLORER_SCAN_HERE => {
                if let Some(entry) = self.explorer_selected_entry() {
                    let dir = if entry.is_dir {
                        entry.path
                    } else {
                        entry.parent
                    };
                    self.page = PAGE_OVERVIEW;
                    self.open(dir);
                }
            }
            ACT_EXPLORER_TRASH_OPEN => {
                if self.explorer_selected_entry().is_some() {
                    self.explorer_confirm_open = true;
                }
            }
            ACT_EXPLORER_TRASH_CANCEL => self.explorer_confirm_open = false,
            ACT_EXPLORER_TRASH_CONFIRM => {
                self.explorer_confirm_open = false;
                if let Some(entry) = self.explorer_selected_entry() {
                    let item = TrashItem {
                        path: entry.path,
                        bytes: entry.size,
                        reason: "Removed from Storage Explorer".into(),
                    };
                    self.explorer_selected = None;
                    let noun = if entry.is_dir { "folder" } else { "file" };
                    self.worker.clean(self.root.clone(), vec![item], noun);
                }
            }
            a if a >= ACT_EXPLORE_LARGEST_BASE => {
                let target = self.with_report(|r| {
                    r.largest_files
                        .get(index(ACT_EXPLORE_LARGEST_BASE))
                        .map(|f| f.path.clone())
                });
                if let Some(Some(path)) = target {
                    if let Some(parent) = path.parent() {
                        self.explorer_dir = parent.to_path_buf();
                    }
                    self.explorer_selected = Some(path);
                    self.explorer_query.clear();
                    self.page = PAGE_EXPLORER;
                    if self.worker.index_covering(&self.root).is_none() {
                        self.worker.index_folder(self.root.clone(), false);
                    }
                }
            }
            a if a >= ACT_PALETTE_COPY_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_COPY_BASE)) {
                    let s = entry.path.display().to_string();
                    match copy_to_clipboard(&s) {
                        Ok(()) => self.worker.notify("Path copied", s, true),
                        Err(e) => self.worker.notify("Copy failed", e, false),
                    }
                }
            }
            a if a >= ACT_PALETTE_REVEAL_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_REVEAL_BASE))
                    && let Err(e) = reveal_in_file_manager(&entry.path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            a if a >= ACT_EXPLORER_DRILL_BASE => {
                if let Some(entry) = self.explorer_entries().get(index(ACT_EXPLORER_DRILL_BASE))
                    && entry.is_dir
                {
                    self.explorer_dir = entry.path.clone();
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            a if a >= ACT_PALETTE_FILE_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_FILE_BASE)) {
                    let target_dir = if entry.is_dir {
                        entry.path.clone()
                    } else {
                        entry.parent.clone()
                    };
                    self.explorer_dir = target_dir;
                    self.explorer_selected = Some(entry.path.clone());
                    self.explorer_query.clear();
                    self.page = PAGE_EXPLORER;
                }
                self.palette_open = false;
                self.palette_query.clear();
            }
            a if a >= ACT_EXPLORER_CRUMB_BASE => {
                let crumbs: Vec<&Path> = self.explorer_dir.ancestors().collect();
                if let Some(dir) = crumbs.iter().rev().nth(index(ACT_EXPLORER_CRUMB_BASE)) {
                    self.explorer_dir = dir.to_path_buf();
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            a if a >= ACT_EXPLORER_ROW_BASE => {
                if let Some(entry) = self.explorer_entries().get(index(ACT_EXPLORER_ROW_BASE)) {
                    self.explorer_selected = Some(entry.path.clone());
                }
            }
            a if a >= ACT_REVEAL_JUNK_BASE => {
                if let Some(path) = self
                    .with_report(|r| {
                        r.junk
                            .get(index(ACT_REVEAL_JUNK_BASE))
                            .map(|j| j.path.clone())
                    })
                    .flatten()
                    && let Err(e) = reveal_in_file_manager(&path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            a if a >= ACT_REVEAL_CLUTTER_BASE => {
                if let ClutterState::Ready(items) = self.worker.clutter_state()
                    && let Some(item) = items.get(index(ACT_REVEAL_CLUTTER_BASE))
                {
                    let _ = reveal_in_file_manager(&item.path);
                }
            }
            a if a >= ACT_REVEAL_APP_BASE => {
                if let AppsState::Ready(apps) = self.worker.apps_state()
                    && let Some(app) = apps.get(index(ACT_REVEAL_APP_BASE))
                {
                    let _ = reveal_in_file_manager(&app.app_path);
                }
            }
            a if a >= ACT_REVEAL_REPO_BASE => {
                if let ReposState::Ready(repos) = self.worker.repos_state()
                    && let Some(repo) = repos.get(index(ACT_REVEAL_REPO_BASE))
                {
                    let _ = reveal_in_file_manager(&repo.path);
                }
            }
            a if a >= ACT_REVEAL_LARGEST_BASE => {
                if let Some(path) = self
                    .with_report(|r| {
                        r.largest_files
                            .get(index(ACT_REVEAL_LARGEST_BASE))
                            .map(|f| f.path.clone())
                    })
                    .flatten()
                {
                    let _ = reveal_in_file_manager(&path);
                }
            }
            a if a >= ACT_CLUTTER_ITEM_BASE => {
                if let ClutterState::Ready(items) = self.worker.clutter_state()
                    && let Some(item) = items.get(index(ACT_CLUTTER_ITEM_BASE))
                    && !self.clutter_selected.remove(&item.path)
                {
                    self.clutter_selected.insert(item.path.clone());
                }
            }
            a if a >= ACT_DEEP_ITEM_BASE => {
                if let DeepState::Ready(report) = self.worker.deep_state()
                    && let Some(item) = report.items.get(index(ACT_DEEP_ITEM_BASE))
                    && !self.deep_selected.remove(&item.path)
                {
                    self.deep_selected.insert(item.path.clone());
                }
            }
            a if a >= ACT_SYS_KILL_BASE => {
                if let SystemState::Ready { snapshot, .. } = self.worker.system_state()
                    && let Some(proc_) = snapshot.processes.get(index(ACT_SYS_KILL_BASE))
                    && !proc_.protected
                {
                    self.sys_kill_confirm = Some((proc_.pid, proc_.name.clone()));
                }
            }
            a if a >= ACT_PLAN_STEP_BASE => {
                if let PlanState::Ready(plan) = self.worker.plan_state()
                    && let Some(step) = plan.steps.get(index(ACT_PLAN_STEP_BASE))
                    && !self.plan_excluded.remove(&step.step_id)
                {
                    self.plan_excluded.insert(step.step_id);
                }
            }
            a if a >= ACT_APP_TRASH_BASE => {
                self.app_confirm_idx = Some(index(ACT_APP_TRASH_BASE));
            }
            a if a >= ACT_REPO_ITEM_BASE => {
                if let ReposState::Ready(repos) = self.worker.repos_state()
                    && let Some(repo) = repos.get(index(ACT_REPO_ITEM_BASE))
                    && !self.repo_selected.remove(&repo.path)
                {
                    self.repo_selected.insert(repo.path.clone());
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

fn rules_file() -> Option<PathBuf> {
    history_file().map(|p| p.with_file_name("rules.json"))
}

fn index_cache_file() -> Option<PathBuf> {
    history_file().map(|p| p.with_file_name("file_index.json"))
}

fn prefs_file() -> Option<PathBuf> {
    history_file().map(|p| p.with_file_name("preferences.json"))
}

fn backup_targets_file() -> Option<PathBuf> {
    history_file().map(|p| p.with_file_name("backup_targets.json"))
}

fn backup_history_file() -> Option<PathBuf> {
    history_file().map(|p| p.with_file_name("backup_history.json"))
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

/// Copies UTF-8 text to the OS clipboard without extra crate dependencies.
fn copy_to_clipboard(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("pbcopy");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = Command::new("clip");
        c.creation_flags(CREATE_NO_WINDOW);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xclip");
        c.args(["-selection", "clipboard"]);
        c
    };
    let mut child = cmd
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("clipboard command exited with {status}"))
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
    let data = NSData::with_bytes(APP_ICON_PNG);
    if let Some(img) = NSImage::initWithData(NSImage::alloc(), &data) {
        let app = NSApplication::sharedApplication(mtm);
        unsafe { app.setApplicationIconImage(Some(&img)) };
    }
}

#[cfg(not(target_os = "macos"))]
fn set_macos_dock_icon() {}
