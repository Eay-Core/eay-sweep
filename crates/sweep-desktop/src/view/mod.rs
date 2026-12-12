mod drives;
mod dupes;
mod files;
mod history;
mod junk;
mod kit;
mod overview;
mod trash;

use crate::worker::{DupState, RootState};
use crate::*;
use eayui_components::{
    AlertBanner, AlertDialog, BadgeTone, Breadcrumb, BreadcrumbItem, Button, ButtonVariant,
    ControlSize, IconKind, Navbar, Sidebar, SidebarGroup, SidebarItem, Spinner, Toast, ToastTone,
    ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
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
        (PAGE_ORGANIZE, _) => coming_soon(arena, t),
        (PAGE_TRASH, _) => trash::view(app, arena, t),
        (PAGE_JUNK, Some(r)) => junk::view(app, r, arena, t),
        (PAGE_FILES, Some(r)) => files::view(app, r, arena, t),
        (_, Some(r)) => overview::view(r, arena, t),
        (_, None) => status_view(app, &state, arena, t),
    };
    let content = match (app.page, drives::view(app, arena, t)) {
        (PAGE_OVERVIEW, Some(d)) => {
            ui!(arena, t => Column(w_full, gap: t.space.md, children: [d, content]))
        }
        _ => content,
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
    let toast = app.worker.notice().filter(|n| n.id > app.dismissed_notice);
    ui!(arena, t =>
        Row(w_full, h_full, bg: c.canvas, children: [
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
                Container(absolute, inset: (None, Some(t.space.lg), Some(t.space.lg), None), z_index: 300, child: Toast(
                    n.title,
                    n.text,
                    tone: if n.ok { ToastTone::Success } else { ToastTone::Warning },
                    on_dismiss: ACT_TOAST_DISMISS,
                    width: 360.0,
                ))
            }
            if app.empty_trash_open {
                AlertDialog(
                    "Empty the Trash?",
                    "Everything in the Trash is deleted permanently. This can't be undone, and earlier cleanups can no longer be undone either.",
                    ACT_EMPTY_TRASH_CANCEL,
                    ACT_EMPTY_TRASH_CONFIRM,
                    labels: ("Cancel", "Empty Trash"),
                )
            }
            if let Some(desc) = files_confirm {
                AlertDialog(
                    "Move selected files to Trash?",
                    desc,
                    ACT_FILES_TRASH_CANCEL,
                    ACT_FILES_TRASH_CONFIRM,
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some(desc) = dup_confirm {
                AlertDialog(
                    "Move duplicate copies to Trash?",
                    desc,
                    ACT_DUP_TRASH_CANCEL,
                    ACT_DUP_TRASH_CONFIRM,
                    labels: ("Cancel", "Move to Trash"),
                )
            }
            if let Some(desc) = confirm {
                AlertDialog(
                    "Move selected junk to Trash?",
                    desc,
                    ACT_TRASH_CANCEL,
                    ACT_TRASH_CONFIRM,
                    labels: ("Cancel", "Move to Trash"),
                )
            }
        ])
    )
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
            "An agent proposes a tidier folder structure for you to approve.",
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
        SidebarItem::new(label, app.page == page, ACT_PAGE_BASE + page as u64).icon(icon)
    };
    let mut junk = item("Junk", PAGE_JUNK, IconKind::Sparkles);
    if let Some(r) = report
        && !r.junk.is_empty()
    {
        junk = junk.badge(format_bytes(r.junk.iter().map(|j| j.bytes).sum()));
    }
    let mut trash_item = item("Trash", PAGE_TRASH, IconKind::Trash);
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
    let soon =
        |label: &'static str, page: usize, icon: IconKind| item(label, page, icon).badge("Soon");
    let mut locations: Vec<SidebarItem> = app
        .roots
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let item = SidebarItem::new(root_label(r), *r == app.root, ACT_ROOT_BASE + i as u64)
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
            ACT_PAGE_BASE + PAGE_OVERVIEW as u64,
        )
        .icon(IconKind::Folder);
        locations.push(if running.contains(&app.root) {
            item.badge("…")
        } else {
            item
        });
    }
    locations.push(SidebarItem::new("Choose folder…", false, ACT_PICK_FOLDER).icon(IconKind::Plus));
    let drives: Vec<SidebarItem> = app
        .drives
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let item = SidebarItem::new(&d.label, d.mount == app.root, ACT_DRIVE_BASE + i as u64)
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
                item("Overview", PAGE_OVERVIEW, IconKind::Grid),
                item("Largest files", PAGE_FILES, IconKind::File),
            ],
        ),
        SidebarGroup::new(
            "Clean",
            [
                junk,
                dupes,
                trash_item,
                item("History & Undo", PAGE_HISTORY, IconKind::Clock),
            ],
        ),
        SidebarGroup::new("Drives", drives),
        SidebarGroup::new("Locations", locations),
        SidebarGroup::new(
            "Coming soon",
            [soon("AI Organize", PAGE_ORGANIZE, IconKind::Sparkles)],
        ),
    ];
    let collapsed = app.sidebar_collapsed;
    let jobs = match running.len() + app.worker.dup_running() {
        0 => "Storage manager".to_string(),
        1 => "1 job running…".to_string(),
        n => format!("{n} jobs running…"),
    };
    let footer = match report {
        Some(r) if !collapsed => format!("{} on disk", format_bytes(r.total_bytes)),
        _ => String::new(),
    };
    ui!(arena, t =>
        Sidebar(
            groups,
            id: 0x5357_4545_5001,
            width: SIDEBAR_W,
            collapsed: collapsed,
            header: Row(gap: t.space.sm, items_center, p: t.space.xs, children: [
                Container(w: 28.0, h: 28.0, rounded: t.radius.md, bg: c.accent, items_center, justify_center, child:
                    Text("es", size: t.type_scale.small, weight: Bold, color: c.on_accent)
                ),
                if !collapsed {
                    Column(children: [
                        Text("eay-sweep", weight: SemiBold),
                        Text(jobs, size: t.type_scale.caption, color: c.text_muted),
                    ])
                }
            ]),
            footer: Container(p: t.space.xs, child: Text(footer, size: t.type_scale.caption, color: c.text_muted)),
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
                BreadcrumbItem::link(label, ACT_CRUMB_BASE + i as u64)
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
                    Button("Cancel scan", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: ACT_CANCEL_SCAN),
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
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    Text(scanned, size: t.type_scale.caption, color: c.text_muted),
                    Button(label, variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: ACT_SCAN),
                ])
            )
        }
    };
    ui!(arena, t =>
        Navbar(
            height: 52.0,
            on_toggle_sidebar: ACT_SIDEBAR_TOGGLE,
            left: [Breadcrumb(crumbs, separator: "›")],
            right: [action],
        )
    )
}

/// Scanning / cleaning / failed / idle states for pages that need a report.
fn status_view(app: &SweepApp, state: &RootState, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let folder = root_label(&app.root);
    match state {
        RootState::Scanning { started, entries } => {
            let body = progress(
                arena,
                t,
                format!("Scanning {}", app.root.display()),
                *entries,
                *started,
            );
            kit::panel(
                arena,
                t,
                "Scanning",
                "Reading sizes; nothing is changed.",
                None,
                body,
            )
        }
        RootState::Cleaning { started } => {
            let body = progress(arena, t, "Moving to Trash".to_string(), 0, *started);
            kit::panel(arena, t, "Cleaning", "", None, body)
        }
        RootState::Failed(err) => {
            let retry = ui!(arena, t => Button("Try again", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: ACT_SCAN));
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
            let scan = ui!(arena, t => Button(format!("Scan {folder}"), variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: ACT_SCAN));
            let pick = ui!(arena, t => Button("Choose another folder…", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: ACT_PICK_FOLDER));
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

fn progress(
    arena: &mut UiArena,
    t: &EayTheme,
    what: String,
    entries: u64,
    started: std::time::Instant,
) -> NodeId {
    let c = &t.colors;
    let detail = if entries > 0 {
        format!(
            "{} entries · {}s",
            fmt_count(entries),
            started.elapsed().as_secs()
        )
    } else {
        format!("{}s", started.elapsed().as_secs())
    };
    ui!(arena, t =>
        Column(gap: t.space.sm, children: [
            Row(gap: t.space.sm, items_center, children: [
                Spinner(),
                Text(what, weight: SemiBold),
            ]),
            Text(detail, color: c.text_muted, size: t.type_scale.small, family: Mono),
            Text(
                "Runs in the background: switch pages or folders and come back any time.",
                color: c.text_muted,
                size: t.type_scale.caption,
            ),
        ])
    )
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
                Button("Open Full Disk Access settings", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: ACT_OPEN_FDA),
            ]),
        ])
    )
}

fn coming_soon(arena: &mut UiArena, t: &EayTheme) -> NodeId {
    kit::empty(
        arena,
        t,
        IconKind::Sparkles,
        "AI Organize is on the way",
        "Planned for Phase 3: describe how you want a folder tidied, review the proposed moves, then apply or undo them.",
        Vec::new(),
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
