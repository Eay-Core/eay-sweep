mod files;
mod junk;
mod overview;

use crate::worker::Status;
use crate::*;
use eayui_components::{
    AlertDialog, Breadcrumb, BreadcrumbItem, Button, ButtonVariant, ControlSize, IconKind, Navbar,
    Sidebar, SidebarGroup, SidebarItem, Spinner, Toast, ToastTone, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use std::path::Path;
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const SCROLL_PAGE: u64 = 1;
const SIDEBAR_W: f32 = 232.0;

/// Dashboard shell: sidebar navigation, navbar (breadcrumb + scan), scrolling page body.
pub fn root(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let status = app.worker.status();
    let report = match &*status {
        Status::Ready { report, .. } => Some(&**report),
        _ => None,
    };
    let sidebar = sidebar(app, status.busy(), report, arena, t);
    let navbar = navbar(app, &status, arena, t);
    let (title, subtitle) = page_meta(app.page);
    let content = match (app.page, &*status) {
        (PAGE_DUPLICATES | PAGE_HISTORY | PAGE_ORGANIZE, _) => coming_soon(app.page, arena, t),
        (_, Status::Ready { report, .. }) => match app.page {
            PAGE_JUNK => junk::view(app, report, arena, t),
            PAGE_FILES => files::view(report, arena, t),
            _ => overview::view(report, arena, t),
        },
        (_, status) => status_view(app, status, arena, t),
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
    let toast = match &*status {
        Status::Ready {
            notice: Some(n), ..
        } if !app.toast_dismissed => Some(n),
        _ => None,
    };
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
                    if n.ok { "Cleaned" } else { "Cleaned with errors" },
                    n.text.as_str(),
                    tone: if n.ok { ToastTone::Success } else { ToastTone::Warning },
                    on_dismiss: ACT_TOAST_DISMISS,
                    width: 360.0,
                ))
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
    busy: bool,
    report: Option<&ScanReport>,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let item = |label: &'static str, page: usize, icon: IconKind| {
        SidebarItem::new(label, app.page == page, ACT_PAGE_BASE + page as u64).icon(icon)
    };
    let mut junk = item("Junk", PAGE_JUNK, IconKind::Sparkles);
    if let Some(r) = report {
        junk = junk.badge(format_bytes(r.junk.iter().map(|j| j.bytes).sum()));
    }
    let soon =
        |label: &'static str, page: usize, icon: IconKind| item(label, page, icon).badge("Soon");
    let mut locations: Vec<SidebarItem> = app
        .roots
        .iter()
        .enumerate()
        .map(|(i, r)| {
            SidebarItem::new(root_label(r), *r == app.root, ACT_ROOT_BASE + i as u64)
                .icon(IconKind::Folder)
        })
        .collect();
    locations.push(SidebarItem::new("Choose folder…", false, ACT_PICK_FOLDER).icon(IconKind::Plus));
    let groups = [
        SidebarGroup::new(
            "Analyze",
            [
                item("Overview", PAGE_OVERVIEW, IconKind::Grid),
                item("Largest files", PAGE_FILES, IconKind::File),
            ],
        ),
        SidebarGroup::new("Clean", [junk]),
        SidebarGroup::new("Locations", locations),
        SidebarGroup::new(
            "Coming soon",
            [
                soon("Duplicates", PAGE_DUPLICATES, IconKind::Copy),
                soon("History & Undo", PAGE_HISTORY, IconKind::Clock),
                soon("AI Organize", PAGE_ORGANIZE, IconKind::Sparkles),
            ],
        ),
    ];
    let collapsed = app.sidebar_collapsed;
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
                        Text(if busy { "Working…" } else { "Storage manager" }, size: t.type_scale.caption, color: c.text_muted),
                    ])
                }
            ]),
            footer: Container(p: t.space.xs, child: Text(footer, size: t.type_scale.caption, color: c.text_muted)),
        )
    )
}

fn navbar(app: &SweepApp, status: &Status, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let busy = status.busy();
    let scanning = matches!(status, Status::Scanning(_));
    let crumbs: Vec<&Path> = app.root.ancestors().collect();
    let last = crumbs.len() - 1;
    let crumbs: Vec<BreadcrumbItem> = crumbs
        .iter()
        .rev()
        .enumerate()
        .map(|(i, p)| {
            let label = root_label(p);
            if i == last || busy {
                BreadcrumbItem::current(label)
            } else {
                BreadcrumbItem::link(label, ACT_CRUMB_BASE + i as u64)
            }
        })
        .collect();
    let c = &t.colors;
    let scanned = match status {
        Status::Ready { scanned_at, .. } => ago(*scanned_at),
        _ => String::new(),
    };
    let action = if scanning {
        ui!(arena, t => Button("Cancel scan", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: ACT_CANCEL_SCAN))
    } else {
        ui!(arena, t =>
            Row(gap: t.space.sm, items_center, children: [
                Text(scanned, size: t.type_scale.caption, color: c.text_muted),
                Button(
                    if matches!(status, Status::Ready { .. }) { "Rescan" } else { "Scan" },
                    variant: ButtonVariant::Primary,
                    size: ControlSize::Sm,
                    loading: busy,
                    disabled: busy,
                    on_click: ACT_SCAN,
                ),
            ])
        )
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

/// Idle / scanning / failed states for pages that need a report.
fn status_view(app: &SweepApp, status: &Status, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let body = match status {
        Status::Scanning(started) | Status::Cleaning(started) => {
            let what = if matches!(status, Status::Cleaning(_)) {
                "Moving to Trash"
            } else {
                "Scanning"
            };
            ui!(arena, t =>
                Column(gap: t.space.sm, children: [
                    Row(gap: t.space.sm, items_center, children: [
                        Spinner(),
                        Text(format!("{what} {}", app.root.display()), weight: SemiBold),
                    ]),
                    Text(
                        format!("{} entries · {}s", fmt_count(app.worker.progress()), started.elapsed().as_secs()),
                        color: c.text_muted,
                        size: t.type_scale.small,
                        family: Mono,
                    ),
                ])
            )
        }
        Status::Failed(err) => {
            ui!(arena, t => Text(format!("Scan failed: {err}"), color: c.danger))
        }
        _ => {
            let cancelled = matches!(status, Status::Idle { cancelled: true });
            ui!(arena, t =>
                Column(gap: t.space.sm, children: [
                    Text(if cancelled { "Scan cancelled." } else { "Pick a location, then press Scan." }, weight: SemiBold),
                    Text(
                        "eay-sweep only reads until you confirm. Junk goes to the Trash, so it can be restored.",
                        color: c.text_muted,
                        size: t.type_scale.small,
                    ),
                ])
            )
        }
    };
    card(arena, t, "Scan", body)
}

fn coming_soon(page: usize, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let phase = if page == PAGE_ORGANIZE {
        "Phase 3"
    } else {
        "Phase 2"
    };
    let body = ui!(arena, t =>
        Column(gap: t.space.sm, children: [
            Text(format!("Planned for {phase} of the roadmap."), weight: SemiBold),
            Text("This page will fill in when the feature ships.", color: c.text_muted, size: t.type_scale.small),
        ])
    );
    card(arena, t, "Coming soon", body)
}

/// Card container used by every page section.
fn card(arena: &mut UiArena, t: &EayTheme, title: &str, body: NodeId) -> NodeId {
    let c = &t.colors;
    ui!(arena, t =>
        Column(w_full, gap: t.space.sm, p: t.space.md, bg: c.surface, border: (1.0, c.border), rounded: t.radius.lg, children: [
            Text(title, weight: SemiBold),
            body,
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
