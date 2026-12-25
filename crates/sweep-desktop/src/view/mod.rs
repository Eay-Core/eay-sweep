mod apps;
pub mod backdrop;
pub mod backup;
mod chrome;
mod clutter;
mod dev_deep;
mod drives;
mod dupes;
mod explorer;
mod files;
mod growth;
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
mod ring;
mod rules;
mod system;
mod trash;

use chrome::{navbar, sidebar};
use palette::global_search_modal;
pub use palette::palette_resolved_action;

use crate::worker::RootState;
use crate::*;
use eayui_components::{
    AlertBanner, AlertDialog, Badge, BadgeTone, Breadcrumb, BreadcrumbItem, Button, ButtonVariant,
    CommandItem, ControlSize, Icon, IconKind, Image, ImageShape, Sidebar, SidebarGroup,
    SidebarItem, Status, StatusKind, TextInput, filter_commands, ui,
};

const BRAND_LOGO_PNG: &[u8] = include_bytes!("../../../../assets/eay-sweep-mark-256.png");
use eayui_core::{
    AccessRole, BoxDecoration, DecorateNode, EayTheme, FontWeight, NodeId, Rgba, Shortcut, UiArena,
    div,
};
use std::path::{Path, PathBuf};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const SCROLL_PAGE: u64 = 1;
const SCROLL_SIDEBAR: u64 = 0x5357_4545_5003;
const SIDEBAR_W: f32 = 232.0;
/// Track key of the page header, which is as wide as the page.
const PAGE_WIDTH: u64 = 0x5357_4545_5002;

/// Width of the page body, whatever the sidebar and window do. Estimated in the first frame.
fn page_width(arena: &mut UiArena, t: &EayTheme) -> f32 {
    arena
        .watched_width(PAGE_WIDTH)
        .unwrap_or(arena.viewport_width - SIDEBAR_W - 2.0 * t.space.sm - 2.0 * t.space.lg)
}

/// Makes `node` scroll in the room it gets in a column. Its scrollbar is a thin line, and has its
/// full width while the pointer is on it.
/// shortcut: eayui 0.25 has no style for scrollbars, so an edge cuts most of it off. Use the style
/// when there is one.
fn thin_scrollbar(arena: &mut UiArena, node: NodeId, id: u64) -> NodeId {
    /// How much of the 8 px that eayui draws the scrollbar in is cut off.
    const CUT: f32 = 6.0;
    let used = [arena.hovered_scrollbar, arena.active_scrollbar].contains(&Some(id));
    let cut = arena
        .animate_spring(id ^ 0x5342_0000_0000, if used { 0.0 } else { CUT })
        .clamp(0.0, CUT);
    let style = &mut arena.nodes[node].style;
    style.clip = true;
    style.scroll_id = Some(id);
    style.width_full = false;
    style.position_absolute = true;
    style.inset = [Some(0.0), Some(-cut), Some(0.0), Some(0.0)];
    // The content stays where it is.
    style.padding.right += cut;
    div()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip()
        .child(node)
        .build(arena)
}

/// Dashboard shell: sidebar navigation, navbar (breadcrumb + scan), scrolling page body.
pub fn root(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    arena.on_shortcut(Shortcut::primary('k'), msg(ACT_PALETTE_TOGGLE));
    arena.on_shortcut(Shortcut::primary('r'), msg(ACT_SCAN));
    arena.on_shortcut(Shortcut::primary('o'), msg(ACT_PICK_FOLDER));
    let state = app.worker.state(&app.root);
    let running = app.worker.running();
    let report = match &state {
        RootState::Ready { report, .. } => Some(&**report),
        _ => None,
    };
    // Dialogs, the search and toasts below are built with `t`: they float over text.
    let page = backdrop::page_theme(&app.prefs, app.dark_mode, arena.reduced_transparency, t);
    let mut sidebar = sidebar(app, &running, report, arena, &page);
    let mut navbar = navbar(app, &state, arena, &page);
    if app.prefs.glass {
        let glass =
            BoxDecoration::new().liquid_glass(backdrop::glass(&app.prefs, app.dark_mode, t));
        sidebar = sidebar.decorate(arena, glass.clone());
        navbar = navbar.decorate(arena, glass);
    }
    let navbar = ui!(arena, t => Container(w_full, pt: t.space.sm, pr: t.space.sm, child: navbar));
    let (title, subtitle) = page_meta(app.page);
    let content = match (app.page, report) {
        (PAGE_DUPLICATES, _) => dupes::view(app, arena, &page),
        (PAGE_HISTORY, _) => history::view(app, arena, &page),
        (PAGE_ORGANIZE, _) => organize::view(app, arena, &page),
        (PAGE_SYSTEM, _) => system::view(app, arena, &page),
        (PAGE_DEV_DEEP, _) => dev_deep::view(app, arena, &page),
        (PAGE_CLUTTER, _) => clutter::view(app, arena, &page),
        (PAGE_REPOS, _) => repos::view(app, arena, &page),
        (PAGE_APPS, _) => apps::view(app, arena, &page),
        (PAGE_RULES, _) => rules::view(app, arena, &page),
        (PAGE_TRASH, _) => trash::view(app, arena, &page),
        (PAGE_EXPLORER, _) => explorer::view(app, arena, &page),
        (PAGE_BACKUP, _) => backup::view(app, arena, &page),
        (PAGE_PREFS, _) => prefs::view(app, arena, &page),
        (PAGE_MAP, Some(r)) => map::view(r, arena, &page),
        (PAGE_JUNK, Some(r)) => junk::view(app, r, arena, &page),
        (PAGE_FILES, Some(r)) => files::view(app, r, arena, &page),
        (_, Some(r)) => overview::view(app, r, arena, &page),
        (_, None) => status_view(app, &state, arena, &page),
    };
    let update_bar = update_banner(app, arena, &page);
    let content = match (app.page, drives::view(app, arena, &page)) {
        // One drive is already in the sidebar and in the header of the report.
        (PAGE_OVERVIEW, Some(d)) if report.is_none() || app.drives.len() > 1 => {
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
    let app_confirm = app.app_to_remove().map(|a| {
        let mut desc = format!("The app: {}.", format_bytes(a.app_bytes));
        if !a.leftovers.is_empty() {
            desc += &format!(
                " Its settings and data: {} in {}, such as:",
                format_bytes(a.leftover_bytes()),
                plural(a.leftovers.len() as u64, "place")
            );
        }
        for l in a.leftovers.iter().take(5) {
            let name = l.path.file_name().unwrap_or_default().to_string_lossy();
            desc += &format!("\n{} · {name} · {}", l.kind, format_bytes(l.bytes));
        }
        desc += "\nEverything goes to the Trash and can be restored.";
        (format!("Move {} to Trash?", a.name), desc)
    });
    let sys_kill_confirm = app.sys_kill_confirm.as_ref().map(|(pid, name)| {
        (
            format!("Quit {name}?"),
            format!("Asks process {pid} to close by itself. Unsaved work in that app may be lost."),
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
    let size = (arena.viewport_width, arena.viewport_height);
    let backdrop = backdrop::window(&app.prefs, app.dark_mode, size, arena, t);
    let toasts = app.toasts.view(arena, t);
    let body = ui!(arena, t =>
        Column(gap: t.space.lg, p: t.space.lg, children: [
            Column(w_full, gap: t.space.xs, track_bounds: PAGE_WIDTH, children: [
                Text(title, size: t.type_scale.title, weight: Bold),
                Text(subtitle, color: page.colors.text_muted, size: t.type_scale.small),
            ]),
            content,
        ])
    );
    let body = thin_scrollbar(arena, body, SCROLL_PAGE);
    let root = ui!(arena, t =>
        Row(w_full, h_full, pt: crate::TITLE_BAR, clip, children: [
            for layer in backdrop { layer }
            // The sidebar is a free-height card; a stretching row makes it fill the window.
            Row(h_full, items_stretch, p: t.space.sm, child: sidebar),
            Column(grow: 1.0, min_w: 0.0, h_full, children: [
                navbar,
                body,
            ]),
            if arena.files_hovering { drop_hint(arena, t) }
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
            if let Some(toasts) = toasts { toasts }
        ])
    );
    show_dialog_text(arena);
    root
}

/// The text of an [`AlertDialog`] scrolls and grows, which gives it no height in a dialog that
/// is as high as its content.
/// shortcut: works around eayui 0.25, remove it when the dialog there shows its text.
fn show_dialog_text(arena: &mut UiArena) {
    let texts: Vec<NodeId> = arena
        .nodes
        .iter()
        .filter(|n| {
            n.accessible
                .as_ref()
                .is_some_and(|a| a.role == AccessRole::AlertDialog)
        })
        .filter_map(|n| n.children.get(1).copied())
        .collect();
    for text in texts {
        arena.nodes[text].style.flex_grow = 0.0;
    }
}

/// Shown while files are held over the window.
fn drop_hint(arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    ui!(arena, t =>
        Container(
            absolute,
            inset: (Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            z_index: 240,
            bg: c.canvas.with_alpha(0.72),
            border: (2.0, c.accent),
            items_center,
            justify_center,
            child: Column(gap: t.space.sm, items_center, children: [
                Icon(IconKind::FolderOpen, size: 36.0, color: c.accent),
                Text("Drop a folder to scan it", size: t.type_scale.heading, weight: SemiBold),
                Text("Drop a file to scan the folder it is in. Nothing is changed.", size: t.type_scale.small, color: c.text_muted),
            ])
        )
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
            "Build output, dependencies and caches that your tools and apps can recreate.",
        ),
        PAGE_FILES => (
            "Largest files",
            "The biggest individual files in this folder.",
        ),
        PAGE_DUPLICATES => ("Duplicates", "Find identical files and keep one copy."),
        PAGE_HISTORY => ("History & Undo", "Every cleanup, reversible in one click."),
        PAGE_ORGANIZE => (
            "AI Organize",
            "Get a plan for tidying this folder. Nothing moves until you approve it.",
        ),
        PAGE_MAP => (
            "Storage map",
            "Every folder and file as a block, sized by the space it takes.",
        ),
        PAGE_EXPLORER => (
            "Explorer",
            "Browse folders by size, search every file, and act on what you find.",
        ),
        PAGE_BACKUP => (
            "Cloud Backup",
            "Back up or offload files to external drives, S3-compatible buckets (AWS/R2/MinIO/B2), WebDAV, or rclone remotes.",
        ),
        PAGE_PREFS => (
            "Preferences",
            "Appearance, excluded folders, notifications and updates.",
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
            "Cleanup rules that run for you, and access for AI tools.",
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
        } => scan_bento(app, *entries, *started, stats, arena, t),
        RootState::Cleaning { started } => {
            let body = progress(arena, t, "Moving items to Trash".to_string(), 0, *started);
            kit::panel(
                arena,
                t,
                "Cleaning in progress",
                "Every path was checked before moving to the Trash.",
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

/// The logo in a ring that breathes with the time a job has run.
fn beacon(size: f32, elapsed_s: f64, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let logo = Image::memory(BRAND_LOGO_PNG.to_vec())
        .size(size, size)
        .shape(ImageShape::Rounded)
        .bordered(false)
        .build(arena, t);
    let glow = if arena.reduced_motion {
        0.5
    } else {
        0.5 - 0.5 * (elapsed_s * std::f64::consts::PI).cos() as f32
    };
    let accent = t.colors.accent;
    ui!(arena, t =>
        Container(
            p: 9.0,
            rounded: t.radius.lg,
            bg: accent.with_alpha(0.06 + 0.10 * glow),
            border: (1.0, accent.with_alpha(0.25 + 0.45 * glow)),
            child: logo,
        )
    )
}

/// A number that changes many times a second. All digits are equally wide, so it stands still.
/// The mono font only comes in the regular weight; another weight falls back to the normal font.
fn counter(value: &str, size: f32, color: Rgba, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    ui!(arena, t => Text(value, size: size, family: Mono, color: color, no_wrap: true))
}

/// The Overview while its folder is scanned: what was found, and how fast.
fn scan_bento(
    app: &SweepApp,
    entries: u64,
    started: std::time::Instant,
    stats: &crate::worker::ScanStats,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let elapsed = started.elapsed();
    let sizes = app.worker.live_sizes(&app.root);
    let total = counter(&format_bytes(sizes.total), 26.0, c.text, arena, t);
    let centre = ui!(arena, t =>
        Column(gap: 2.0, items_center, children: [
            total,
            Text("found so far", size: t.type_scale.caption, color: c.text_muted),
        ])
    );
    let dark = app.dark_mode;
    let ring = ring::ring(
        &sizes.folders,
        sizes.total,
        236.0,
        Some(centre),
        dark,
        arena,
        t,
    );
    let legend = ring::legend(&sizes.folders, sizes.total, false, dark, arena, t);
    let curve_w = page_width(arena, t) - 2.0 * t.space.lg;
    let curve = overview_stats::speed_curve(&stats.speed, (curve_w, 56.0), arena, t);
    let hero = ui!(arena, t =>
        Container(
            w_full,
            p: t.space.lg,
            rounded: t.radius.lg,
            bg: c.surface,
            border: (1.0, c.border),
            child: Column(w_full, gap: t.space.lg, children: [
                Row(w_full, gap: t.space.xl, items_center, justify_center, wrap, children: [
                    ring,
                    Column(grow: 1.0, basis: 0.0, min_w: 260.0, gap: t.space.md, children: [
                        Column(gap: 2.0, children: [
                            Text(format!("Scanning {}", root_label(&app.root)), size: t.type_scale.label, weight: SemiBold, max_lines: 1),
                            Text("Read-only. Nothing is changed.", size: t.type_scale.caption, color: c.text_muted),
                        ]),
                        // Room for every line, so nothing jumps when one is added.
                        Container(w_full, h: 130.0, child: legend),
                    ]),
                ]),
                // The room is kept, so nothing jumps when the curve starts.
                Container(w_full, h: 56.0, children: [
                    if let Some(cv) = curve { cv }
                ]),
            ])
        )
    );

    let rate = |v: f64| format!("{}/s", fmt_count(v.round() as u64));
    let metrics: Vec<NodeId> = [
        (IconKind::File, c.text_secondary, "Files and folders", fmt_count(entries)),
        (IconKind::Activity, c.info, "Speed now", rate(stats.current_rate)),
        (IconKind::Zap, c.accent, "Peak speed", rate(stats.peak_rate)),
        (IconKind::Clock, c.text_secondary, "Elapsed", format!("{}s", elapsed.as_secs())),
    ]
    .into_iter()
    .map(|(icon, icon_color, title, value)| {
        let value = counter(&value, 22.0, c.text, arena, t);
        ui!(arena, t =>
            Column(
                grow: 1.0,
                basis: 0.0,
                min_w: 170.0,
                p: t.space.md,
                gap: t.space.sm,
                rounded: t.radius.lg,
                bg: c.surface,
                border: (1.0, c.border),
                children: [
                    Row(gap: t.space.xs, items_center, children: [
                        Icon(icon, size: 14.0, color: icon_color),
                        Text(title, size: t.type_scale.caption, weight: SemiBold, color: c.text_secondary),
                    ]),
                    value,
                ]
            )
        )
    })
    .collect();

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
                        Text("Protected folders are skipped", size: t.type_scale.small, weight: SemiBold),
                        Text(
                            "System folders and credentials (.ssh, .gnupg, .aws, .kube, Keychains) can never be cleaned.",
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
            hero,
            Row(w_full, gap: t.space.md, wrap, items_stretch, children: [
                for m in metrics { m }
            ]),
            safety_strip,
        ])
    )
}

/// A job that runs in the background: what it does, for how long, and how much it has read.
fn progress(
    arena: &mut UiArena,
    t: &EayTheme,
    what: String,
    entries: u64,
    started: std::time::Instant,
) -> NodeId {
    let c = &t.colors;
    let elapsed = started.elapsed();
    let beacon = beacon(22.0, elapsed.as_secs_f64(), arena, t);
    let mut figures = Vec::new();
    if entries > 0 {
        figures.push(("Files and folders", fmt_count(entries)));
    }
    figures.push(("Elapsed", format!("{}s", elapsed.as_secs())));
    let figures: Vec<NodeId> = figures
        .into_iter()
        .map(|(label, value)| {
            let value = counter(&value, 22.0, c.text, arena, t);
            ui!(arena, t =>
                Column(gap: 2.0, items_end, children: [
                    Text(label, size: t.type_scale.caption, color: c.text_muted),
                    value,
                ])
            )
        })
        .collect();
    ui!(arena, t =>
        Container(
            w_full,
            p: t.space.lg,
            rounded: t.radius.lg,
            bg: c.surface,
            border: (1.0, c.border),
            child: Row(w_full, justify_between, items_center, wrap, gap: t.space.md, children: [
                Row(gap: t.space.md, items_center, children: [
                    beacon,
                    Column(gap: 2.0, children: [
                        Text(what, size: t.type_scale.label, weight: SemiBold),
                        Text(
                            "Runs in the background. You can open other pages.",
                            color: c.text_muted,
                            size: t.type_scale.caption,
                        ),
                    ]),
                ]),
                Row(gap: t.space.xl, items_center, children: [
                    for f in figures { f }
                ]),
            ])
        )
    )
}

/// Explains privacy-protected folders and links to the Full Disk Access settings.
fn fda_banner(arena: &mut UiArena, t: &EayTheme, message: &str, can_hide: bool) -> NodeId {
    if !cfg!(target_os = "macos") {
        return ui!(arena, t =>
            AlertBanner("Some folders can't be read", message.to_string(), tone: BadgeTone::Warning)
        );
    }
    ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            // Solid, so that the desktop does not swallow the coloured text.
            Container(w_full, bg: t.colors.surface.with_alpha(1.0), rounded: t.radius.md, child:
                AlertBanner(
                    "Full Disk Access needed",
                    format!(
                        "{message}\n\
                         Turn on eay-sweep in the Full Disk Access settings, then restart it.\n\
                         Already on? That switch is for an older copy. Turning it off and on does not help: \
                         remove eay-sweep from the list with the minus button, add it again with plus, then restart it.\n\
                         Started from a terminal? Allow the terminal app instead."
                    ),
                    tone: BadgeTone::Warning,
                )
            ),
            Row(gap: t.space.sm, children: [
                Button("Open Full Disk Access settings", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_OPEN_FDA)),
                if can_hide { Button("Don't show again", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_FDA_HIDE)) }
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
        3600..86_400 => format!("Scanned {} h ago", secs / 3600),
        _ => format!("Scanned {} ago", plural(secs / 86_400, "day")),
    }
}

/// The folder `path` is in, relative to `root` when it is below it.
fn parent_hint(path: &Path, root: &Path) -> String {
    let parent = path.parent().unwrap_or(path);
    match parent.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.display().to_string(),
        _ => parent.display().to_string(),
    }
}

/// `1 folder`, `2,048 folders`, `3 matches`.
pub(crate) fn plural(n: u64, noun: &str) -> String {
    let end = match n {
        1 => "",
        _ if noun.ends_with('s') || noun.ends_with("ch") => "es",
        _ => "s",
    };
    format!("{} {noun}{end}", fmt_count(n))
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
    fn plural_spells_the_ending() {
        assert_eq!(super::plural(1, "process"), "1 process");
        assert_eq!(super::plural(40, "process"), "40 processes");
        assert_eq!(super::plural(2, "match"), "2 matches");
        assert_eq!(super::plural(0, "cache"), "0 caches");
    }

    #[test]
    fn fmt_count_groups_thousands() {
        assert_eq!(super::fmt_count(0), "0");
        assert_eq!(super::fmt_count(999), "999");
        assert_eq!(super::fmt_count(1000), "1,000");
        assert_eq!(super::fmt_count(2_307_772), "2,307,772");
    }

    /// A self-running animation redraws the whole window, glass included, at the display's rate.
    #[test]
    fn job_screens_do_not_ask_for_frames() {
        let (mut arena, t) = Default::default();
        let started = std::time::Instant::now();
        let stats = crate::worker::ScanStats {
            speed: vec![1.0, 3.0, 2.0],
            ..Default::default()
        };
        let app = crate::SweepApp::new();
        super::scan_bento(&app, 1_234, started, &stats, &mut arena, &t);
        super::progress(&mut arena, &t, "Listing".into(), 5, started);
        assert!(!arena.wants_continuous_frame);
    }
}
