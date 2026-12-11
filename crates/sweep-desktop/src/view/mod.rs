mod files;
mod junk;
mod overview;

use crate::worker::Status;
use crate::*;
use eayui_components::{
    AlertDialog, BadgeTone, Breadcrumb, BreadcrumbItem, Button, ButtonVariant, ControlSize,
    Spinner, StatTile, Tabs, Toast, ToastTone, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use std::path::Path;
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const SCROLL_PAGE: u64 = 1;

pub fn root(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let status = app.worker.status();
    let header = header(app, &status, arena, t);
    let body = match &*status {
        Status::Idle { cancelled } => ui!(arena, t =>
            Column(gap: t.space.sm, children: [
                Text(if *cancelled { "Scan cancelled." } else { "Pick a folder, then press Scan." }, weight: SemiBold),
                Text(
                    "eay-sweep only reads until you confirm. Junk goes to the Trash, so it can be restored.",
                    color: c.text_muted,
                    size: t.type_scale.small,
                ),
            ])
        ),
        Status::Scanning(started) | Status::Cleaning(started) => {
            let what = if matches!(*status, Status::Cleaning(_)) {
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
                        format!(
                            "{} entries · {}s",
                            fmt_count(app.worker.progress()),
                            started.elapsed().as_secs()
                        ),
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
        Status::Ready { report, .. } => report_view(app, report, arena, t),
    };
    let confirm = match &*status {
        Status::Ready { report, .. } if app.confirm_open => {
            let (n, bytes) = selection(app, report);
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
        Column(w_full, h_full, bg: c.canvas, children: [
            header,
            Column(w_full, grow: 1.0, gap: t.space.lg, p: t.space.lg, scroll_y: SCROLL_PAGE, children: [body]),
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

fn header(app: &SweepApp, status: &Status, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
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
    ui!(arena, t =>
        Row(w_full, items_center, justify_between, wrap, gap: t.space.md, p: t.space.lg, bg: c.surface, border: (1.0, c.border), children: [
            Column(gap: t.space.xs, children: [
                Text("eay-sweep", size: t.type_scale.title, weight: Bold),
                Breadcrumb(crumbs, separator: "›"),
            ]),
            Row(gap: t.space.sm, items_center, wrap, children: [
                for (i, r) in app.roots.iter().enumerate() {
                    Button(
                        root_label(r),
                        variant: if *r == app.root { ButtonVariant::Secondary } else { ButtonVariant::Ghost },
                        size: ControlSize::Sm,
                        disabled: busy,
                        on_click: ACT_ROOT_BASE + i as u64,
                    )
                }
                Button("Choose folder…", variant: ButtonVariant::Outline, size: ControlSize::Sm, disabled: busy, on_click: ACT_PICK_FOLDER),
                if scanning {
                    Button("Cancel", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: ACT_CANCEL_SCAN)
                } else {
                    Button("Scan", variant: ButtonVariant::Primary, size: ControlSize::Sm, loading: busy, disabled: busy, on_click: ACT_SCAN)
                }
            ]),
        ])
    )
}

fn report_view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let junk_total: u64 = r.junk.iter().map(|j| j.bytes).sum();
    let tabs = [
        ("Overview".to_string(), ACT_TAB_BASE),
        (
            format!("Junk · {}", format_bytes(junk_total)),
            ACT_TAB_BASE + 1,
        ),
        ("Largest files".to_string(), ACT_TAB_BASE + 2),
    ];
    let content = match app.tab {
        TAB_JUNK => junk::view(app, r, arena, t),
        TAB_FILES => files::view(r, arena, t),
        _ => overview::view(r, arena, t),
    };
    ui!(arena, t =>
        Column(w_full, gap: t.space.lg, children: [
            Row(w_full, gap: t.space.md, wrap, children: [
                StatTile("On disk", format_bytes(r.total_bytes)),
                StatTile("Files", fmt_count(r.file_count)),
                StatTile("Folders", fmt_count(r.dir_count)),
                StatTile(
                    "Reclaimable junk",
                    format_bytes(junk_total),
                    tag: (format!("{} folders", fmt_count(r.junk.len() as u64)), BadgeTone::Warning),
                ),
            ]),
            Tabs(tabs, app.tab),
            content,
        ])
    )
}

/// Card container used by every tab section.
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
