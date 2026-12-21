mod apps;
pub mod backup;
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
mod prefs;
mod repos;
mod rules;
mod system;
mod trash;

use crate::worker::{DupState, RootState};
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

fn sidebar(
    app: &SweepApp,
    running: &[PathBuf],
    report: Option<&ScanReport>,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let item = |label: &'static str, page: usize, icon: IconKind| {
        SidebarItem::new(label, app.page == page, msg(ACT_PAGE_BASE + page as u64)).icon(icon)
    };
    let mut junk = item("Junk", PAGE_JUNK, IconKind::Zap);
    if let Some(r) = report
        && !r.junk.is_empty()
    {
        junk = junk.badge(format_bytes(r.junk.iter().map(|j| j.bytes).sum()));
    }
    let mut trash_item = item("Trash", PAGE_TRASH, IconKind::Trash2);
    if let Some(trash) = trash_dir()
        && let RootState::Ready { report, .. } = app.worker.state(&trash)
        && report.unreadable.first() != Some(&trash)
        && report.total_bytes > 0
    {
        trash_item = trash_item.badge(format_bytes(report.total_bytes));
    }
    let mut dupes = item("Duplicates", PAGE_DUPLICATES, IconKind::Copy);
    match app.worker.dup_state(&app.root) {
        DupState::Running { .. } => dupes = dupes.badge("…"),
        DupState::Ready(report) if report.wasted_bytes() > 0 => {
            dupes = dupes.badge(format_bytes(report.wasted_bytes()));
        }
        _ => {}
    }
    let mut locations: Vec<SidebarItem> = app
        .roots
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let item =
                SidebarItem::new(root_label(r), *r == app.root, msg(ACT_ROOT_BASE + i as u64))
                    .icon(IconKind::Folder);
            if running.contains(r) {
                item.badge("…")
            } else {
                item
            }
        })
        .collect();
    // A folder reached by drilling in or the breadcrumb is shown too while it is current.
    if !app.roots.contains(&app.root) && !app.drives.iter().any(|d| d.mount == app.root) {
        let item = SidebarItem::new(
            root_label(&app.root),
            true,
            msg(ACT_PAGE_BASE + PAGE_OVERVIEW as u64),
        )
        .icon(IconKind::Folder);
        locations.push(if running.contains(&app.root) {
            item.badge("…")
        } else {
            item
        });
    }
    locations
        .push(SidebarItem::new("Choose folder…", false, msg(ACT_PICK_FOLDER)).icon(IconKind::Plus));
    let drives: Vec<SidebarItem> = app
        .drives
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let item = SidebarItem::new(
                &d.label,
                d.mount == app.root,
                msg(ACT_DRIVE_BASE + i as u64),
            )
            .icon(IconKind::HardDrive);
            if running.contains(&d.mount) {
                item.badge("…")
            } else {
                item.badge(format!("{} free", format_bytes(d.available)))
            }
        })
        .collect();
    let groups = [
        SidebarGroup::new(
            "Analyze",
            [
                item("Overview", PAGE_OVERVIEW, IconKind::LayoutDashboard),
                item("Storage map", PAGE_MAP, IconKind::PieChart),
                item("Explorer", PAGE_EXPLORER, IconKind::FolderOpen),
                item("Largest files", PAGE_FILES, IconKind::Files),
                item("Processes & Ports", PAGE_SYSTEM, IconKind::Cpu),
            ],
        ),
        SidebarGroup::new(
            "Clean",
            [
                junk,
                dupes,
                item("Git repos", PAGE_REPOS, IconKind::FolderGit),
                item("Dev & AI caches", PAGE_DEV_DEEP, IconKind::Brain),
                item("Clutter", PAGE_CLUTTER, IconKind::Sparkles),
                item("Uninstaller", PAGE_APPS, IconKind::Package),
                trash_item,
                item("History & Undo", PAGE_HISTORY, IconKind::History),
            ],
        ),
        SidebarGroup::new(
            "Automate",
            [
                item("AI Organize", PAGE_ORGANIZE, IconKind::Wand2),
                item("Backup", PAGE_BACKUP, IconKind::CloudUpload),
                item("Rules & MCP", PAGE_RULES, IconKind::Sliders),
                item("Preferences", PAGE_PREFS, IconKind::Settings),
            ],
        ),
        SidebarGroup::new("Drives", drives),
        SidebarGroup::new("Locations", locations),
    ];
    let collapsed = app.sidebar_collapsed;
    let total_jobs = running.len() + app.worker.dup_running() + app.worker.index_running();
    let jobs = match total_jobs {
        0 => "Storage manager".to_string(),
        1 => "1 job running…".to_string(),
        n => format!("{n} jobs running…"),
    };
    let footer_node = if total_jobs > 0 && !collapsed {
        ui!(arena, t =>
            Row(w_full, p: t.space.xs, gap: t.space.xs, items_center, children: [
                Text(format!("{total_jobs} active"), size: t.type_scale.caption, color: c.text_muted),
                Container(grow: 1.0, min_w: 0.0),
                Button("Cancel all", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: msg(ACT_CANCEL_ALL_JOBS)),
            ])
        )
    } else if !collapsed {
        let ver_label = format!("v{}", crate::worker::APP_VERSION);
        let check_label = match app.worker.update_status() {
            sweep_domain::entities::updater::UpdateStatus::Checking => "Checking…",
            sweep_domain::entities::updater::UpdateStatus::Available(_) => "Update!",
            _ => "Updates",
        };
        ui!(arena, t =>
            Row(w_full, p: t.space.xs, gap: t.space.xs, items_center, children: [
                Text(ver_label, size: t.type_scale.caption, color: c.text_muted),
                Container(grow: 1.0, min_w: 0.0),
                Button(check_label, variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_CHECK)),
            ])
        )
    } else {
        ui!(arena, t => Container(p: t.space.xs))
    };
    let logo = Image::memory(BRAND_LOGO_PNG.to_vec())
        .size(30.0, 30.0)
        .shape(ImageShape::Rounded)
        .bordered(false)
        .build(arena, t);
    ui!(arena, t =>
        Sidebar(
            groups,
            id: 0x5357_4545_5001,
            width: SIDEBAR_W,
            collapsed: collapsed,
            header: Row(gap: t.space.sm, items_center, p: t.space.xs, children: [
                logo,
                if !collapsed {
                    Column(children: [
                        Text("eay-sweep", weight: SemiBold),
                        Text(jobs, size: t.type_scale.caption, color: c.text_muted),
                    ])
                }
            ]),
            footer: footer_node,
        )
    )
}

fn navbar(app: &SweepApp, state: &RootState, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let crumbs: Vec<&Path> = app.root.ancestors().collect();
    let last = crumbs.len() - 1;
    let crumbs: Vec<BreadcrumbItem> = crumbs
        .iter()
        .rev()
        .enumerate()
        .map(|(i, p)| {
            let label = root_label(p);
            if i == last {
                BreadcrumbItem::current(label)
            } else {
                BreadcrumbItem::link(label, msg(ACT_CRUMB_BASE + i as u64))
            }
        })
        .collect();
    let action = match state {
        RootState::Scanning { .. }
        | RootState::Ready {
            rescanning: Some(_),
            ..
        } => {
            let info = match state {
                RootState::Ready {
                    rescanning: Some(n),
                    ..
                } => format!("Rescanning… {} entries", fmt_count(*n)),
                _ => String::new(),
            };
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    Text(info, size: t.type_scale.caption, color: c.text_muted),
                    Button("Cancel scan", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: msg(ACT_CANCEL_SCAN)),
                ])
            )
        }
        RootState::Cleaning { .. } => ui!(arena, t =>
            Button("Cleaning…", variant: ButtonVariant::Primary, size: ControlSize::Sm, loading: true, disabled: true)
        ),
        _ => {
            let (label, scanned) = match state {
                RootState::Ready { scanned_at, .. } => ("Rescan", ago(*scanned_at)),
                _ => ("Scan", String::new()),
            };
            let scan_btn = Button::new(label)
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm)
                .leading_icon(IconKind::RefreshCw)
                .on_click(msg(ACT_SCAN))
                .build(arena, t);
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    if !scanned.is_empty() {
                        Text(scanned, size: t.type_scale.caption, color: c.text_muted, no_wrap: true)
                    }
                    scan_btn,
                ])
            )
        }
    };
    let running = app.worker.running();
    let busy = !running.is_empty() || app.worker.dup_running() > 0;
    let status_dot = Status::new(
        if busy { "Working" } else { "Ready" },
        if busy {
            StatusKind::Building
        } else {
            StatusKind::Online
        },
    )
    .build(arena, t);
    let palette_btn = Button::new("Commands")
        .variant(ButtonVariant::Outline)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::Search)
        .on_click(msg(ACT_PALETTE_OPEN))
        .build(arena, t);
    let toggle_icon = if app.sidebar_collapsed {
        IconKind::PanelLeft
    } else {
        IconKind::PanelLeftClose
    };
    let sidebar_btn = ui!(arena, t =>
        Container(
            w: 30.0,
            h: 30.0,
            rounded: t.radius.md,
            bg: c.canvas,
            border: (1.0, c.border),
            items_center,
            justify_center,
            on_click: msg(ACT_SIDEBAR_TOGGLE),
            child: Icon(toggle_icon, size: 15.0, color: c.text_secondary),
        )
    );
    let theme_btn = ui!(arena, t =>
        Container(
            w: 30.0,
            h: 30.0,
            rounded: t.radius.md,
            bg: c.canvas,
            border: (1.0, c.border),
            items_center,
            justify_center,
            on_click: msg(ACT_THEME_TOGGLE),
            child: Icon(
                if app.dark_mode { IconKind::Sun } else { IconKind::Moon },
                size: 15.0,
                color: c.text_secondary,
            ),
        )
    );
    let divider = ui!(arena, t => Container(w: 1.0, h: 18.0, bg: c.border));
    let bar = ui!(arena, t =>
        Container(
            w_full,
            h: 52.0,
            px: t.space.md,
            rounded: t.radius.lg,
            bg: c.surface,
            border: (1.0, c.border),
            child: Row(w_full, h_full, justify_between, items_center, gap: t.space.md, children: [
                Row(min_w: 0.0, grow: 1.0, gap: t.space.sm, items_center, clip, children: [
                    sidebar_btn,
                    divider,
                    Breadcrumb(crumbs, separator: "›"),
                ]),
                Row(gap: t.space.sm, items_center, children: [
                    palette_btn,
                    theme_btn,
                    Container(w: 1.0, h: 18.0, bg: c.border),
                    status_dot,
                    action,
                ]),
            ])
        )
    );
    ui!(arena, t =>
        Container(w_full, pt: t.space.sm, pr: t.space.sm, child: bar)
    )
}

/// Actionable items shown inside the `CommandPalette`.
pub fn palette_items(app: &SweepApp) -> Vec<CommandItem<'static>> {
    let mut items = vec![
        CommandItem::new("Overview", msg(ACT_PAGE_BASE + PAGE_OVERVIEW as u64))
            .detail("Disk summary, charts & treemap"),
        CommandItem::new("Storage map", msg(ACT_PAGE_BASE + PAGE_MAP as u64))
            .detail("Full-width interactive GPU treemap"),
        CommandItem::new("Explorer", msg(ACT_PAGE_BASE + PAGE_EXPLORER as u64))
            .detail("Storage browser with inspector & quick actions"),
        CommandItem::new("Largest files", msg(ACT_PAGE_BASE + PAGE_FILES as u64))
            .detail("Smart size, age, and type filter"),
        CommandItem::new("Junk cleaner", msg(ACT_PAGE_BASE + PAGE_JUNK as u64))
            .detail("Caches & rebuildable build folders"),
        CommandItem::new("Duplicates", msg(ACT_PAGE_BASE + PAGE_DUPLICATES as u64))
            .detail("3-stage BLAKE3 duplicate finder"),
        CommandItem::new("Git repos", msg(ACT_PAGE_BASE + PAGE_REPOS as u64))
            .detail("Clean dormant repository build output"),
        CommandItem::new("Processes & Ports", msg(ACT_PAGE_BASE + PAGE_SYSTEM as u64))
            .detail("RAM/Swap gauges, top processes & listening ports"),
        CommandItem::new("Dev & AI caches", msg(ACT_PAGE_BASE + PAGE_DEV_DEEP as u64))
            .detail("Ollama, HuggingFace, Xcode, Docker & global caches"),
        CommandItem::new("Clutter sweep", msg(ACT_PAGE_BASE + PAGE_CLUTTER as u64))
            .detail("Screenshots, empty folders, 0-byte files & broken links"),
        CommandItem::new("Uninstaller", msg(ACT_PAGE_BASE + PAGE_APPS as u64))
            .detail("Remove apps with matched leftovers"),
        CommandItem::new("AI Organize", msg(ACT_PAGE_BASE + PAGE_ORGANIZE as u64))
            .detail("Dry-run ActionPlan organizer"),
        CommandItem::new("Rules & MCP", msg(ACT_PAGE_BASE + PAGE_RULES as u64))
            .detail("Saved rules & stdio MCP server"),
        CommandItem::new("Trash", msg(ACT_PAGE_BASE + PAGE_TRASH as u64))
            .detail("Inspect and empty Trash"),
        CommandItem::new("History & Undo", msg(ACT_PAGE_BASE + PAGE_HISTORY as u64))
            .detail("Restore earlier cleanups"),
        CommandItem::new("Scan current folder", msg(ACT_SCAN)).detail("Refresh disk report"),
        CommandItem::new("Scan Git repositories", msg(ACT_REPOS_SCAN))
            .detail("Find dormant repo build folders"),
        CommandItem::new("Scan installed apps", msg(ACT_APPS_SCAN))
            .detail("Find apps & matching leftovers"),
        CommandItem::new("Smart local tidy", msg(ACT_PLAN_LOCAL))
            .detail("Draft category organize plan"),
        CommandItem::new("Ask eay-core AI", msg(ACT_PLAN_AI))
            .detail("Draft AI ActionPlan via localhost:20129"),
        CommandItem::new("Choose folder...", msg(ACT_PICK_FOLDER)).detail("Open folder picker"),
        CommandItem::new("Toggle Dark / Light theme", msg(ACT_THEME_TOGGLE))
            .detail("Switch Obsidian Dark / Alabaster Light"),
    ];
    for i in 0..app.drives.len().min(6) {
        let label = match i {
            0 => "Open drive #1",
            1 => "Open drive #2",
            2 => "Open drive #3",
            3 => "Open drive #4",
            4 => "Open drive #5",
            _ => "Open drive #6",
        };
        items.push(
            CommandItem::new(label, msg(ACT_DRIVE_BASE + i as u64)).detail("Scan mounted drive"),
        );
    }
    items
}

/// Resolves the action ID at `selected` in the combined Global Search + Command palette.
pub fn palette_resolved_action(app: &SweepApp, selected: usize) -> Option<ActionId> {
    let mut actions: Vec<ActionId> = Vec::new();
    let file_hits = app.palette_file_hits();
    for i in 0..file_hits.len() {
        actions.push(ACT_PALETTE_FILE_BASE + i as u64);
    }
    let cmds = palette_items(app);
    for cmd in filter_commands(&cmds, &app.palette_query)
        .into_iter()
        .take(12)
    {
        actions.push(cmd.action_id);
    }
    if actions.is_empty() {
        None
    } else {
        Some(actions[selected.min(actions.len() - 1)])
    }
}

/// Global instant search & command launcher (`Cmd+K`): searches indexed files/folders
/// (supporting `ext:dmg`, `*.pdf`, `>100mb`, `is:dir`) alongside pages & commands.
fn global_search_modal(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let file_hits = app.palette_file_hits();
    let cmds = palette_items(app);
    let filtered_cmds: Vec<_> = filter_commands(&cmds, &app.palette_query)
        .into_iter()
        .take(if file_hits.is_empty() { 10 } else { 6 })
        .collect();
    let total_rows = file_hits.len() + filtered_cmds.len();
    let active_idx = if total_rows == 0 {
        0
    } else {
        app.palette_selected.min(total_rows - 1)
    };

    let mut rows: Vec<NodeId> = Vec::new();
    if !file_hits.is_empty() {
        rows.push(ui!(arena, t =>
            Container(px: t.space.sm, pt: t.space.xs, pb: 2.0, child:
                Text("FILES & FOLDERS", size: t.type_scale.caption, weight: SemiBold, color: c.text_muted)
            )
        ));
        for (i, entry) in file_hits.iter().enumerate() {
            let selected = i == active_idx;
            let (icon, tint) = if entry.is_dir {
                (IconKind::Folder, Some(c.accent))
            } else {
                icons::file_icon(&entry.path)
            };
            let folder_hint = entry
                .parent
                .strip_prefix(&app.root)
                .ok()
                .map(|p| p.display().to_string())
                .filter(|p| !p.is_empty())
                .unwrap_or_else(|| entry.parent.display().to_string());
            let size_label = format_bytes(entry.size);
            let bg = if selected { c.elevated } else { c.surface };
            rows.push(ui!(arena, t =>
                Container(
                    w_full,
                    px: t.space.sm,
                    py: t.space.xs,
                    rounded: t.radius.md,
                    bg: bg,
                    on_click: msg(ACT_PALETTE_FILE_BASE + i as u64),
                    child: Row(w_full, gap: t.space.sm, items_center, children: [
                        Icon(icon, size: 16.0, color: tint.unwrap_or(c.text_muted)),
                        Column(grow: 1.0, min_w: 0.0, gap: 1.0, children: [
                            Text(entry.name.clone(), size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }),
                            Text(folder_hint, size: t.type_scale.caption, color: c.text_muted),
                        ]),
                        Badge(if entry.is_dir { "Folder" } else if !entry.ext.is_empty() { entry.ext.as_str() } else { "File" }, tone: BadgeTone::Neutral),
                        Text(size_label, size: t.type_scale.caption, weight: SemiBold, color: c.text_secondary),
                        Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::ExternalLink, on_click: msg(ACT_PALETTE_REVEAL_BASE + i as u64)),
                        Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::Copy, on_click: msg(ACT_PALETTE_COPY_BASE + i as u64)),
                    ])
                )
            ));
        }
    }

    if !filtered_cmds.is_empty() {
        rows.push(ui!(arena, t =>
            Container(px: t.space.sm, pt: t.space.xs, pb: 2.0, child:
                Text("PAGES & COMMANDS", size: t.type_scale.caption, weight: SemiBold, color: c.text_muted)
            )
        ));
        for (j, cmd) in filtered_cmds.iter().enumerate() {
            let selected = file_hits.len() + j == active_idx;
            let bg = if selected { c.elevated } else { c.surface };
            let detail = cmd.detail.unwrap_or("");
            rows.push(ui!(arena, t =>
                Container(
                    w_full,
                    px: t.space.sm,
                    py: t.space.xs,
                    rounded: t.radius.md,
                    bg: bg,
                    on_click: msg(cmd.action_id),
                    child: Row(w_full, gap: t.space.sm, items_center, children: [
                        Icon(IconKind::ChevronRight, size: 14.0, color: if selected { c.accent } else { c.text_muted }),
                        Text(cmd.label, size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }),
                        Container(grow: 1.0, min_w: 0.0, child:
                            Text(detail, size: t.type_scale.caption, color: c.text_muted)
                        ),
                    ])
                )
            ));
        }
    }

    if total_rows == 0 {
        rows.push(ui!(arena, t =>
            Container(w_full, p: t.space.lg, child:
                Text("No matching files or commands. Try ext:dmg, >100mb, or is:dir.", size: t.type_scale.small, color: c.text_muted)
            )
        ));
    }

    let index_status = match app.worker.index_state(&app.root) {
        IndexState::Running { entries, .. } => format!("Indexing… {entries} items"),
        IndexState::Ready(idx) => {
            if idx.truncated {
                format!("Indexed {}+ items (capped)", idx.entries.len())
            } else {
                format!("Indexed {} items", idx.entries.len())
            }
        }
        IndexState::Failed(e) => format!("Index error: {e}"),
        IndexState::Cancelled => "Index cancelled".into(),
        IndexState::Idle => "Index idle — press Cmd+K or open Explorer".into(),
    };

    let list_col = div().col().w_full().gap(2.0).children(rows).build(arena);
    let modal_w = (arena.viewport_width - 64.0).clamp(420.0, 680.0);
    let search_input = TextInput::new(app.palette_query.as_str())
        .placeholder("Search files (ext:dmg, >100mb, is:dir) or jump to page…")
        .field_id(FIELD_PALETTE)
        .size(ControlSize::Sm)
        .build(arena, t);
    let modal_card = ui!(arena, t =>
        Container(
            w: modal_w,
            max_h: (arena.viewport_height - 140.0).max(260.0),
            bg: c.surface,
            border: (1.0, c.border_strong),
            rounded: t.radius.lg,
            p: t.space.md,
            gap: t.space.sm,
            clip,
            child: Column(w_full, gap: t.space.sm, children: [
                Row(w_full, gap: t.space.sm, items_center, children: [
                    Icon(IconKind::Search, size: 16.0, color: c.accent),
                    Container(grow: 1.0, min_w: 0.0, child: search_input),
                    Button("Esc", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_PALETTE_CLOSE)),
                ]),
                Container(w_full, max_h: (arena.viewport_height - 260.0).max(160.0), scroll_y: 99, clip, child: list_col),
                Row(w_full, gap: t.space.sm, items_center, children: [
                    Text(index_status, size: t.type_scale.caption, color: c.text_muted),
                    Container(grow: 1.0, min_w: 0.0),
                    Text("↑↓ navigate · Enter open in Explorer", size: t.type_scale.caption, color: c.text_muted),
                ]),
            ])
        )
    );
    ui!(arena, t =>
        Container(
            absolute,
            inset: (Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            z_index: 250,
            bg: eayui_core::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.55 },
            on_click: msg(ACT_PALETTE_CLOSE),
            child: Column(w_full, h_full, items_center, pt: 72.0, children: [modal_card])
        )
    )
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
