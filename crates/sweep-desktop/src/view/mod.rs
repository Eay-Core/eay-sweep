mod apps;
pub mod backup;
mod chrome;
mod clutter;
mod dev_deep;
mod drives;
mod dupes;
mod explorer;
mod files;
mod history;
mod icons;
mod junk;
mod kit;
mod map;
mod organize;
mod overview;
mod overview_stats;
mod palette;
mod prefs;
mod repos;
mod rules;
mod system;
mod trash;

use chrome::{navbar, sidebar};
use palette::global_search_modal;
pub use palette::palette_resolved_action;

use crate::worker::RootState;
use crate::*;
use eayui_components::{
    AlertBanner, AlertDialog, Badge, BadgeTone, BorderBeam, Breadcrumb, BreadcrumbItem, Button,
    ButtonVariant, CommandItem, ControlSize, Icon, IconKind, Image, ImageShape, LoadingDots,
    PulseRings, RollingNumber, Sidebar, SidebarGroup, SidebarItem, Status, StatusKind, TextInput,
    Toast, ToastTone, filter_commands, ui,
};

const BRAND_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/eay-sweep-mark-256.png");
use eayui_core::{EayTheme, FontWeight, Gradient, NodeId, UiArena, div};
use std::path::{Path, PathBuf};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const SCROLL_PAGE: u64 = 1;
const SIDEBAR_W: f32 = 232.0;

/// Dashboard shell: sidebar navigation, navbar (breadcrumb + scan), scrolling page body.
pub fn root(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let state = app.worker.state(&app.root);
    let running = app.worker.running();
    let report = match &state {
        RootState::Ready { report, .. } => Some(&**report),
        _ => None,
    };
    let sidebar = sidebar(app, &running, report, arena, t);
    let navbar = navbar(app, &state, arena, t);
    let (title, subtitle) = page_meta(app.page);
    let content = match (app.page, report) {
        (PAGE_DUPLICATES, _) => dupes::view(app, arena, t),
        (PAGE_HISTORY, _) => history::view(app, arena, t),
        (PAGE_ORGANIZE, _) => organize::view(app, arena, t),
        (PAGE_SYSTEM, _) => system::view(app, arena, t),
        (PAGE_DEV_DEEP, _) => dev_deep::view(app, arena, t),
        (PAGE_CLUTTER, _) => clutter::view(app, arena, t),
        (PAGE_REPOS, _) => repos::view(app, arena, t),
        (PAGE_APPS, _) => apps::view(app, arena, t),
        (PAGE_RULES, _) => rules::view(app, arena, t),
        (PAGE_TRASH, _) => trash::view(app, arena, t),
        (PAGE_EXPLORER, _) => explorer::view(app, arena, t),
        (PAGE_BACKUP, _) => backup::view(app, arena, t),
        (PAGE_PREFS, _) => prefs::view(app, arena, t),
        (PAGE_MAP, Some(r)) => map::view(r, arena, t),
        (PAGE_JUNK, Some(r)) => junk::view(app, r, arena, t),
        (PAGE_FILES, Some(r)) => files::view(app, r, arena, t),
        (_, Some(r)) => overview::view(app, r, arena, t),
        (_, None) => status_view(app, &state, arena, t),
    };
    let update_bar = update_banner(app, arena, t);
    let content = match (app.page, drives::view(app, arena, t)) {
        (PAGE_OVERVIEW, Some(d)) => {
            ui!(arena, t => Column(w_full, gap: t.space.md, children: [d, content]))
        }
        _ => content,
    };
    let content = match update_bar {
        Some(b) => ui!(arena, t => Column(w_full, gap: t.space.md, children: [b, content])),
        None => content,
    };
    let confirm = match report {
        Some(r) if app.confirm_open => {
            let (n, bytes) = selection(app, r);
            Some(format!(
                "{n} folder(s), {}. They stay in the Trash until you empty it; tools rebuild them on the next build or install.",
                format_bytes(bytes)
            ))
        }
        _ => None,
    };
    let dup_confirm = app.dup_confirm_open.then(|| {
        let n = app.selected_dups();
        format!(
            "{}, {}. One copy of each file stays. They stay in the Trash until you empty it.",
            plural(n.len() as u64, "file"),
            format_bytes(n.iter().map(|i| i.bytes).sum())
        )
    });
    let files_confirm = app.files_confirm_open.then(|| {
        let n = app.selected_files();
        format!(
            "{}, {}. They stay in the Trash until you empty it, and History & Undo can put them back.",
            plural(n.len() as u64, "file"),
            format_bytes(n.iter().map(|i| i.bytes).sum())
        )
    });
    let repo_confirm = app.repo_confirm_open.then(|| {
        let items = app.selected_repo_artifacts();
        format!(
            "{}, {}. Source code and .git remain untouched.",
            plural(items.len() as u64, "build folder"),
            format_bytes(items.iter().map(|i| i.bytes).sum())
        )
    });
    let explorer_confirm = app.explorer_confirm_open.then(|| {
        app.explorer_selected_entry().map(|e| {
            format!(
                "{} ({}). It stays in the Trash until you empty it, and History & Undo can put it back.",
                e.name,
                format_bytes(e.size)
            )
        })
    }).flatten();
    let app_confirm = app.pending_app_removal().map(|(name, items)| {
        let total: u64 = items.iter().map(|i| i.bytes).sum();
        let leftovers = items.len().saturating_sub(1);
        (
            format!("Move {name} to Trash?"),
            format!(
                "Includes app bundle and {} ({}). Everything goes to Trash and can be restored.",
                plural(leftovers as u64, "matched leftover"),
                format_bytes(total)
            ),
        )
    });
    let sys_kill_confirm = app.sys_kill_confirm.as_ref().map(|(pid, name)| {
        (
            format!("Quit {name}?"),
            format!(
                "Sends SIGTERM to PID {pid} so it can shut down cleanly. Unsaved work in that app may be lost."
            ),
        )
    });
    let deep_confirm = app.deep_confirm_open.then(|| {
        let items = app.selected_deep_items();
        format!(
            "{}, {}. They move to Trash first and can be restored from History & Undo.",
            plural(items.len() as u64, "cache folder"),
            format_bytes(items.iter().map(|i| i.bytes).sum())
        )
    });
    let clutter_confirm = app.clutter_confirm_open.then(|| {
        let items = app.selected_clutter_items();
        format!(
            "{}, {}. Everything moves to Trash first and can be restored from History & Undo.",
            plural(items.len() as u64, "clutter item"),
            format_bytes(items.iter().map(|i| i.bytes).sum())
        )
    });
    let toast = app.worker.notice().filter(|n| n.id > app.dismissed_notice);
    let ambient_a = div()
        .absolute()
        .inset(Some(-220.0), Some(-160.0), None, None)
        .w(860.0)
        .h(860.0)
        .bg_gradient(Gradient::radial_stops(
            [0.5, 0.5],
            0.5,
            &[
                c.accent.with_alpha(if app.dark_mode { 0.14 } else { 0.10 }),
                c.accent.with_alpha(0.0),
            ],
        ))
        .build(arena);
    let ambient_b = div()
        .absolute()
        .inset(None, None, Some(-220.0), Some(80.0))
        .w(780.0)
        .h(780.0)
        .bg_gradient(Gradient::radial_stops(
            [0.5, 0.5],
            0.5,
            &[
                c.info.with_alpha(if app.dark_mode { 0.12 } else { 0.08 }),
                c.info.with_alpha(0.0),
            ],
        ))
        .build(arena);
    let canvas_bg = if app.dark_mode {
        Gradient::linear(
            135.0,
            eayui_core::Rgba::hex(0x0A0B10),
            eayui_core::Rgba::hex(0x11151E),
        )
    } else {
        Gradient::linear(
            135.0,
            eayui_core::Rgba::hex(0xF6F7FB),
            eayui_core::Rgba::hex(0xECEFF6),
        )
    };
    let canvas_mesh = div()
        .absolute()
        .inset(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .bg_gradient(canvas_bg)
        .build(arena);
    ui!(arena, t =>
        Row(w_full, h_full, bg: c.canvas, clip, children: [
            canvas_mesh,
            ambient_a,
            ambient_b,
            // The sidebar is a free-height card; a stretching row makes it fill the window.
            Row(h_full, items_stretch, p: t.space.sm, child: sidebar),
            Column(grow: 1.0, min_w: 0.0, h_full, children: [
                navbar,
                // min_h(0) lets the flex child shrink to the window instead of its content height.
                Column(w_full, grow: 1.0, min_h: 0.0, clip, gap: t.space.lg, p: t.space.lg, scroll_y: SCROLL_PAGE, children: [
                    Column(gap: t.space.xs, children: [
                        Text(title, size: t.type_scale.title, weight: Bold),
                        Text(subtitle, color: c.text_muted, size: t.type_scale.small),
                    ]),
                    content,
                ]),
            ]),
            if let Some(n) = toast {
                Container(
                    absolute,
                    inset: (None, Some(t.space.lg), Some(t.space.lg), None),
                    z_index: 300,
                    rounded: t.radius.md,
                    bg: c.surface,
                    child: Toast(
                        n.title,
                        n.text,
                        tone: if n.ok { ToastTone::Success } else { ToastTone::Warning },
                        on_dismiss: msg(ACT_TOAST_DISMISS),
                        width: 360.0,
                    ),
                )
            }
            if app.palette_open {
                global_search_modal(app, arena, t)
            }
            if let Some(desc) = explorer_confirm {
                AlertDialog(
                    "Move item to Trash?",
                    desc,
                    msg(ACT_EXPLORER_TRASH_CANCEL),
                    msg(ACT_EXPLORER_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if app.empty_trash_open {
                AlertDialog(
                    "Empty the Trash?",
                    "Everything in the Trash is deleted permanently. This can't be undone, and earlier cleanups can no longer be undone either.",
                    msg(ACT_EMPTY_TRASH_CANCEL),
                    msg(ACT_EMPTY_TRASH_CONFIRM),
                    labels: ("Cancel", "Empty Trash"),
                )
            }
            if let Some(desc) = repo_confirm {
                AlertDialog(
                    "Clean selected repo build folders?",
                    desc,
                    msg(ACT_REPO_TRASH_CANCEL),
                    msg(ACT_REPO_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some((title, desc)) = app_confirm {
                AlertDialog(
                    title,
                    desc,
                    msg(ACT_APP_REMOVE_CANCEL),
                    msg(ACT_APP_REMOVE_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some(desc) = files_confirm {
                AlertDialog(
                    "Move selected files to Trash?",
                    desc,
                    msg(ACT_FILES_TRASH_CANCEL),
                    msg(ACT_FILES_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some(desc) = dup_confirm {
                AlertDialog(
                    "Move duplicate copies to Trash?",
                    desc,
                    msg(ACT_DUP_TRASH_CANCEL),
                    msg(ACT_DUP_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some((title, desc)) = sys_kill_confirm {
                AlertDialog(
                    title,
                    desc,
                    msg(ACT_SYS_KILL_CANCEL),
                    msg(ACT_SYS_KILL_CONFIRM),
                    labels: ("Cancel", "Quit process"),
                )
            }
            if let Some(desc) = deep_confirm {
                AlertDialog(
                    "Move selected dev caches to Trash?",
                    desc,
                    msg(ACT_DEEP_TRASH_CANCEL),
                    msg(ACT_DEEP_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if app.docker_prune_confirm_open {
                AlertDialog(
                    "Prune Docker build cache?",
                    "Runs `docker builder prune -f` to reclaim unused BuildKit cache. Volumes, images in use, and running containers stay untouched.",
                    msg(ACT_DEEP_DOCKER_PRUNE_CANCEL),
                    msg(ACT_DEEP_DOCKER_PRUNE_CONFIRM),
                    labels: ("Cancel", "Prune cache"),
                )
            }
            if let Some(desc) = clutter_confirm {
                AlertDialog(
                    "Move selected clutter to Trash?",
                    desc,
                    msg(ACT_CLUTTER_TRASH_CANCEL),
                    msg(ACT_CLUTTER_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some(desc) = confirm {
                AlertDialog(
                    "Move selected junk to Trash?",
                    desc,
                    msg(ACT_TRASH_CANCEL),
                    msg(ACT_TRASH_CONFIRM),
                    labels: ("Cancel", "Move to Trash"),
                )
            }
        ])
    )
}

/// In-app auto-updater banner shown when a new release is available, downloading, or ready.
fn update_banner(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> Option<NodeId> {
    use sweep_domain::entities::updater::UpdateStatus;
    if app.worker.update_banner_dismissed() {
        return None;
    }
    let c = &t.colors;
    let status = app.worker.update_status();
    let (title, desc, primary_btn, tone_color) = match status {
        UpdateStatus::Available(ref info) => {
            let size_note = if info.asset_size > 0 {
                format!(" ({})", format_bytes(info.asset_size))
            } else {
                String::new()
            };
            (
                format!("Update available: eay-sweep v{}", info.version),
                format!(
                    "Ready to download {}{}. Verified with SHA-256.",
                    info.asset_name, size_note
                ),
                Some(ui!(arena, t =>
                    Button("Download update", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_DOWNLOAD))
                )),
                c.accent,
            )
        }
        UpdateStatus::Downloading(ref info) => (
            format!("Downloading v{}…", info.version),
            format!(
                "Fetching {} and verifying SHA-256 checksum.",
                info.asset_name
            ),
            None,
            c.info,
        ),
        UpdateStatus::ReadyToInstall { ref info, .. } => (
            format!("eay-sweep v{} is ready to install", info.version),
            "Download verified. Click Install & Restart to apply automatically.".to_string(),
            Some(ui!(arena, t =>
                Button("Install & Restart", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_INSTALL))
            )),
            c.success,
        ),
        UpdateStatus::Installing(ref ver) => (
            format!("Installing v{ver}…"),
            "Handing off to the OS installer and restarting.".to_string(),
            None,
            c.accent,
        ),
        UpdateStatus::Error(ref err) => (
            "Update error".to_string(),
            err.clone(),
            Some(ui!(arena, t =>
                Button("Retry", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_CHECK))
            )),
            c.danger,
        ),
        _ => return None,
    };

    Some(ui!(arena, t =>
        Container(
            w_full,
            p: t.space.sm,
            rounded: t.radius.md,
            bg: c.surface,
            border: (1.0, tone_color),
            child: Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Icon(IconKind::Download, size: 16.0, color: tone_color),
                Column(grow: 1.0, min_w: 180.0, gap: 1.0, children: [
                    Text(title, size: t.type_scale.small, weight: SemiBold),
                    Text(desc, size: t.type_scale.caption, color: c.text_muted),
                ]),
                if let Some(btn) = primary_btn { btn }
                Button("Release notes", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_OPEN_URL)),
                Button("Dismiss", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_DISMISS)),
            ])
        )
    ))
}

fn page_meta(page: usize) -> (&'static str, &'static str) {
    match page {
        PAGE_TRASH => (
            "Trash",
            "Moving to Trash frees space only after the Trash is emptied.",
        ),
        PAGE_JUNK => (
            "Junk",
            "Build output and dependency folders your tools can recreate.",
        ),
        PAGE_FILES => (
            "Largest files",
            "The biggest individual files in this folder.",
        ),
        PAGE_DUPLICATES => ("Duplicates", "Find identical files and keep one copy."),
        PAGE_HISTORY => ("History & Undo", "Every cleanup, reversible in one click."),
        PAGE_ORGANIZE => (
            "AI Organize",
            "Dry-run ActionPlan from Smart Local Rules or eay-core. Review before applying.",
        ),
        PAGE_MAP => (
            "Storage map",
            "Full-width GPU treemap of disk usage. Click any folder block to drill in.",
        ),
        PAGE_EXPLORER => (
            "Explorer",
            "Fast storage-focused folder browser with size bars, search, and quick inspector actions.",
        ),
        PAGE_BACKUP => (
            "Cloud Backup",
            "Back up or offload files to external drives, S3-compatible buckets (AWS/R2/MinIO/B2), WebDAV, or rclone remotes.",
        ),
        PAGE_PREFS => (
            "Preferences",
            "Notification behavior, toast auto-dismiss timer, auto-updater, and appearance.",
        ),
        PAGE_REPOS => (
            "Git repos",
            "Clean build artifacts from dormant repositories without touching source code or .git.",
        ),
        PAGE_APPS => (
            "Uninstaller",
            "Remove installed apps together with their matched cache and data leftovers.",
        ),
        PAGE_RULES => (
            "Rules & MCP",
            "Automated cleanup rules and stdio MCP server for eay-core / eay-workspace.",
        ),
        PAGE_SYSTEM => (
            "Processes & Ports",
            "Live RAM, swap, CPU pressure, top memory processes, and listening TCP dev ports.",
        ),
        PAGE_DEV_DEEP => (
            "Dev & AI caches",
            "AI model weights, Xcode/Simulator caches, global dev caches, and Docker build cache.",
        ),
        PAGE_CLUTTER => (
            "Clutter",
            "Screenshots, empty folders, zero-byte files, and broken symlinks.",
        ),
        _ => ("Overview", "Where the space in this folder goes."),
    }
}

/// Scanning / cleaning / failed / idle states for pages that need a report.
fn status_view(app: &SweepApp, state: &RootState, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let folder = root_label(&app.root);
    match state {
        RootState::Scanning {
            started,
            entries,
            stats,
        } => scan_bento(arena, t, &app.root, *entries, *started, *stats),
        RootState::Cleaning { started } => {
            let body = progress(arena, t, "Moving items to Trash".to_string(), 0, *started);
            kit::panel(
                arena,
                t,
                "Cleaning in progress",
                "SafetyGuard verified every path before moving to Trash.",
                None,
                body,
            )
        }
        RootState::Failed(err) => {
            let retry = ui!(arena, t => Button("Try again", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_SCAN)));
            kit::empty(
                arena,
                t,
                IconKind::AlertTriangle,
                "Scan failed",
                err,
                vec![retry],
            )
        }
        _ => {
            let cancelled = matches!(state, RootState::Cancelled);
            let scan = ui!(arena, t => Button(format!("Scan {folder}"), variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_SCAN)));
            let pick = ui!(arena, t => Button("Choose another folder…", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_PICK_FOLDER)));
            kit::empty(
                arena,
                t,
                IconKind::Search,
                if cancelled {
                    "Scan cancelled"
                } else {
                    "See where your space goes"
                },
                "eay-sweep only reads until you confirm. Anything you clean goes to the Trash and can be undone.",
                vec![scan, pick],
            )
        }
    }
}

/// Symmetrical GPU scan cockpit shown during live disk scans:
/// centered hero card with `BorderBeam` + balanced 4-column speed & elapsed telemetry row.
fn scan_bento(
    arena: &mut UiArena,
    t: &EayTheme,
    root: &Path,
    entries: u64,
    started: std::time::Instant,
    stats: crate::worker::ScanStats,
) -> NodeId {
    let c = &t.colors;
    let elapsed_s = started.elapsed().as_secs_f64();

    let big_count = RollingNumber::new(0x5CA0_0001, entries as f64)
        .size(56.0)
        .color(c.accent)
        .weight(FontWeight::Bold)
        .roll_in(true)
        .build(arena, t);
    let current_val = RollingNumber::new(0x5CA0_0002, stats.current_rate.round())
        .size(30.0)
        .color(c.text)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let peak_val = RollingNumber::new(0x5CA0_0004, stats.peak_rate.round())
        .size(30.0)
        .color(c.accent)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let avg_val = RollingNumber::new(0x5CA0_0005, stats.avg_rate.round())
        .size(30.0)
        .color(c.text)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let elapsed_val = RollingNumber::new(0x5CA0_0003, elapsed_s.floor())
        .size(30.0)
        .color(c.text)
        .weight(FontWeight::Bold)
        .suffix("s")
        .build(arena, t);

    let live_status = Status::new("Scanning live", StatusKind::Building).build(arena, t);
    let logo = Image::memory(BRAND_LOGO_PNG.to_vec())
        .size(26.0, 26.0)
        .shape(ImageShape::Rounded)
        .bordered(false)
        .build(arena, t);
    let beacon = PulseRings::new(logo)
        .size(44.0)
        .color(c.accent)
        .build(arena, t);
    let dots = LoadingDots::new()
        .count(5)
        .size(6.0)
        .color(c.accent)
        .build(arena, t);
    let root_text = root.display().to_string();

    let hero_inner = ui!(arena, t =>
        Column(w_full, gap: t.space.md, items_center, children: [
            Row(w_full, justify_between, items_center, gap: t.space.sm, children: [
                Row(gap: t.space.sm, items_center, children: [live_status, dots]),
                Button("Cancel scan", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: msg(ACT_CANCEL_SCAN)),
            ]),
            Column(w_full, gap: t.space.xs, items_center, children: [
                beacon,
                Text("ENTRIES SCANNED", size: t.type_scale.caption, color: c.text_muted),
                big_count,
                Text(root_text, size: t.type_scale.caption, family: Mono, color: c.text_secondary, no_wrap: true),
            ]),
            Row(w_full, justify_center, items_center, gap: t.space.md, wrap, children: [
                Text("Read-only parallel scan", size: t.type_scale.caption, color: c.text_muted),
                Text("·", size: t.type_scale.caption, color: c.text_muted),
                Text("jwalk + rayon multi-core", size: t.type_scale.caption, family: Mono, color: c.text_muted),
                Text("·", size: t.type_scale.caption, color: c.text_muted),
                Text("Nothing is modified", size: t.type_scale.caption, color: c.text_muted),
            ]),
        ])
    );
    let hero_card = BorderBeam::new(hero_inner)
        .width(1.6)
        .period_secs(3.6)
        .colors(c.info, c.accent)
        .padding(t.space.lg)
        .build(arena, t);

    let metric_card = |icon: IconKind,
                       icon_color,
                       title: &'static str,
                       big: NodeId,
                       unit: &'static str,
                       foot: &'static str,
                       arena: &mut UiArena| {
        ui!(arena, t =>
            Container(
                grow: 1.0,
                basis: 0.0,
                min_w: 170.0,
                h: 132.0,
                p: t.space.md,
                rounded: t.radius.lg,
                bg: c.surface,
                border: (1.0, c.border),
                child: Column(w_full, h_full, justify_between, children: [
                    Row(gap: t.space.xs, items_center, children: [
                        Icon(icon, size: 14.0, color: icon_color),
                        Text(title, size: t.type_scale.caption, weight: SemiBold, color: c.text_secondary),
                    ]),
                    Column(gap: 2.0, children: [
                        big,
                        Text(unit, size: t.type_scale.caption, color: c.text_muted),
                    ]),
                    Text(foot, size: t.type_scale.caption, color: c.text_muted),
                ])
            )
        )
    };

    let m_cur = metric_card(
        IconKind::Activity,
        c.info,
        "Current speed",
        current_val,
        "entries / sec",
        "Rolling window",
        arena,
    );
    let m_peak = metric_card(
        IconKind::Zap,
        c.accent,
        "Peak speed",
        peak_val,
        "entries / sec",
        "Highest observed",
        arena,
    );
    let m_avg = metric_card(
        IconKind::Gauge,
        c.text_secondary,
        "Average speed",
        avg_val,
        "entries / sec",
        "Since scan start",
        arena,
    );
    let m_time = metric_card(
        IconKind::Clock,
        c.text_secondary,
        "Elapsed",
        elapsed_val,
        "seconds",
        "Background worker",
        arena,
    );

    let safety_strip = ui!(arena, t =>
        Container(
            w_full,
            p: t.space.md,
            rounded: t.radius.lg,
            bg: c.elevated,
            border: (1.0, c.border),
            child: Row(w_full, justify_between, items_center, wrap, gap: t.space.sm, children: [
                Row(gap: t.space.sm, items_center, children: [
                    Icon(IconKind::ShieldCheck, size: 18.0, color: c.success),
                    Column(gap: 2.0, children: [
                        Text("SafetyGuard active", size: t.type_scale.small, weight: SemiBold),
                        Text(
                            "System folders and credentials (.ssh, .gnupg, .aws, .kube, Keychains) are blocked automatically.",
                            size: t.type_scale.caption,
                            color: c.text_muted,
                        ),
                    ]),
                ]),
                Text("Trash-first · 1-click Undo", size: t.type_scale.caption, family: Mono, color: c.accent),
            ])
        )
    );

    ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            hero_card,
            Row(w_full, gap: t.space.md, wrap, items_stretch, children: [m_cur, m_peak, m_avg, m_time]),
            safety_strip,
        ])
    )
}

fn progress(
    arena: &mut UiArena,
    t: &EayTheme,
    what: String,
    entries: u64,
    started: std::time::Instant,
) -> NodeId {
    let c = &t.colors;
    let elapsed_s = started.elapsed().as_secs_f64();
    let dots = LoadingDots::new()
        .count(5)
        .size(6.5)
        .color(c.accent)
        .build(arena, t);
    let beacon_logo = Image::memory(BRAND_LOGO_PNG.to_vec())
        .size(22.0, 22.0)
        .shape(ImageShape::Rounded)
        .bordered(false)
        .build(arena, t);
    let radar = PulseRings::new(beacon_logo)
        .size(38.0)
        .rings(3)
        .period_secs(2.2)
        .color(c.accent)
        .build(arena, t);
    let status_pill = Status::new("Running", StatusKind::Building).build(arena, t);
    let timer = RollingNumber::new(0x5CA0_0010, elapsed_s.floor())
        .size(38.0)
        .color(c.accent)
        .weight(FontWeight::Bold)
        .suffix("s")
        .build(arena, t);
    let entry_node = (entries > 0).then(|| {
        let count = RollingNumber::new(0x5CA0_0011, entries as f64)
            .size(38.0)
            .color(c.text)
            .weight(FontWeight::Bold)
            .roll_in(true)
            .build(arena, t);
        ui!(arena, t =>
            Column(gap: 2.0, children: [
                Text("ENTRIES INDEXED", size: t.type_scale.caption, color: c.text_muted),
                count,
            ])
        )
    });
    let inner = ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Row(w_full, justify_between, items_center, wrap, gap: t.space.md, children: [
                Row(gap: t.space.md, items_center, children: [
                    radar,
                    Column(gap: 6.0, children: [
                        Row(gap: t.space.sm, items_center, wrap, children: [
                            status_pill,
                            dots,
                        ]),
                        Text(what, size: t.type_scale.label, weight: SemiBold),
                        Text(
                            "Runs in the background — switch pages or folders anytime.",
                            color: c.text_muted,
                            size: t.type_scale.caption,
                        ),
                    ]),
                ]),
                Row(gap: t.space.xl, items_center, children: [
                    if let Some(e) = entry_node { e }
                    Column(gap: 2.0, children: [
                        Text("ELAPSED", size: t.type_scale.caption, color: c.text_muted),
                        timer,
                    ]),
                ]),
            ]),
        ])
    );
    BorderBeam::new(inner)
        .width(1.8)
        .period_secs(3.2)
        .colors(c.info, c.accent)
        .padding(t.space.lg)
        .build(arena, t)
}

/// Explains privacy-protected folders and links to the Full Disk Access settings.
fn fda_banner(arena: &mut UiArena, t: &EayTheme, message: &str) -> NodeId {
    if !cfg!(target_os = "macos") {
        return ui!(arena, t =>
            AlertBanner("Some folders can't be read", message.to_string(), tone: BadgeTone::Warning)
        );
    }
    ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            AlertBanner(
                "Full Disk Access needed",
                format!(
                    "{message} Allow eay-sweep in Privacy & Security > Full Disk Access, then restart it. \
                     When you start it from a terminal, allow the terminal app instead."
                ),
                tone: BadgeTone::Warning,
            ),
            Row(children: [
                Button("Open Full Disk Access settings", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_OPEN_FDA)),
            ]),
        ])
    )
}

fn selection(app: &SweepApp, r: &ScanReport) -> (usize, u64) {
    r.junk
        .iter()
        .filter(|j| app.selected.contains(&j.path))
        .fold((0, 0), |(n, b), j| (n + 1, b + j.bytes))
}

fn rel(r: &ScanReport, p: &Path) -> String {
    p.strip_prefix(&r.root).unwrap_or(p).display().to_string()
}

fn root_label(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// `Scanned just now`, `Scanned 4 min ago`, `Scanned 2 h ago`.
fn ago(at: std::time::SystemTime) -> String {
    let secs = at.elapsed().map_or(0, |d| d.as_secs());
    match secs {
        0..60 => "Scanned just now".into(),
        60..3600 => format!("Scanned {} min ago", secs / 60),
        _ => format!("Scanned {} h ago", secs / 3600),
    }
}

/// `1 folder`, `2,048 folders`.
fn plural(n: u64, noun: &str) -> String {
    format!("{} {noun}{}", fmt_count(n), if n == 1 { "" } else { "s" })
}

/// `2307772` -> `2,307,772`.
fn fmt_count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn fmt_count_groups_thousands() {
        assert_eq!(super::fmt_count(0), "0");
        assert_eq!(super::fmt_count(999), "999");
        assert_eq!(super::fmt_count(1000), "1,000");
        assert_eq!(super::fmt_count(2_307_772), "2,307,772");
    }
}
