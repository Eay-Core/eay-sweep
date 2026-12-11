use crate::worker::Status;
use crate::*;
use eayui_components::{
    AlertDialog, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize,
    ScrollArea, Spinner, StatTile, TreemapCanvas, TreemapItem, TreemapTone, VirtualList, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const SCROLL_PAGE: u64 = 1;
const SCROLL_JUNK: u64 = 2;
const SCROLL_FILES: u64 = 3;
const TREEMAP_CELLS: usize = 24;
const JUNK_ROW_H: f32 = 44.0;
const TONES: [TreemapTone; 4] = [
    TreemapTone::Accent,
    TreemapTone::Success,
    TreemapTone::Warning,
    TreemapTone::Neutral,
];

pub fn root(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let status = app.worker.status();
    let busy = status.busy();
    if busy {
        arena.wants_continuous_frame = true;
    }
    let header = header(app, busy, arena, t);
    let body = match &*status {
        Status::Idle => ui!(arena, t =>
            Text("Pick a folder and press Scan. Nothing is changed until you confirm.", color: c.text_muted)
        ),
        Status::Scanning | Status::Cleaning => {
            let what = if matches!(*status, Status::Cleaning) {
                "Moving to Trash"
            } else {
                "Scanning"
            };
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    Spinner(),
                    Text(format!("{what}… {} entries", app.worker.progress()), color: c.text_muted),
                ])
            )
        }
        Status::Failed(err) => {
            ui!(arena, t => Text(format!("Scan failed: {err}"), color: c.danger))
        }
        Status::Ready { report, notice } => report_view(app, report, notice.as_deref(), arena, t),
    };
    let confirm = match &*status {
        Status::Ready { report, .. } if app.confirm_open => {
            let (n, bytes) = selection(app, report);
            Some(format!(
                "{n} folder(s), {} total. They can be restored from the Trash; tools regenerate them on the next build or install.",
                format_bytes(bytes)
            ))
        }
        _ => None,
    };
    ui!(arena, t =>
        Column(w_full, h_full, bg: c.canvas, children: [
            header,
            Column(w_full, grow: 1.0, gap: t.space.lg, p: t.space.lg, scroll_y: SCROLL_PAGE, children: [body]),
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

fn header(app: &SweepApp, busy: bool, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    ui!(arena, t =>
        Row(w_full, items_center, justify_between, gap: t.space.md, p: t.space.lg, bg: c.surface, border: (1.0, c.border), children: [
            Column(gap: t.space.xs, children: [
                Text("eay-sweep", size: t.type_scale.title, weight: Bold),
                Text(app.root.display().to_string(), color: c.text_muted, size: t.type_scale.small, family: Mono),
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
                Button("Up", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: busy || app.root.parent().is_none(), on_click: ACT_UP),
                Button("Scan", variant: ButtonVariant::Primary, size: ControlSize::Sm, loading: busy, disabled: busy, on_click: ACT_SCAN),
            ]),
        ])
    )
}

fn report_view(
    app: &SweepApp,
    r: &ScanReport,
    notice: Option<&str>,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let junk_total: u64 = r.junk.iter().map(|j| j.bytes).sum();
    let (n_sel, sel_bytes) = selection(app, r);
    let rel = |p: &std::path::Path| p.strip_prefix(&r.root).unwrap_or(p).display().to_string();

    let labels: Vec<String> = r
        .children
        .iter()
        .take(TREEMAP_CELLS)
        .map(|s| format!("{} · {}", rel(&s.path), format_bytes(s.bytes)))
        .collect();
    let cells: Vec<TreemapItem> = r
        .children
        .iter()
        .zip(&labels)
        .enumerate()
        .filter(|(_, (s, _))| s.bytes > 0)
        .map(|(i, (s, l))| {
            TreemapItem::new(l.as_str(), s.bytes as f64)
                .tone(TONES[i % TONES.len()])
                .on_click(ACT_DRILL_BASE + i as u64)
        })
        .collect();
    let map_w = (arena.viewport_width - 2.0 * t.space.lg).max(320.0);
    let card = |arena: &mut UiArena, title: &str, body: NodeId| {
        ui!(arena, t =>
            Column(w_full, gap: t.space.sm, p: t.space.md, bg: c.surface, border: (1.0, c.border), rounded: t.radius.lg, children: [
                Text(title, weight: SemiBold),
                body,
            ])
        )
    };

    let treemap = ui!(arena, t => TreemapCanvas(&cells, map_w - 2.0 * t.space.md, 280.0));
    let treemap = card(arena, "Space by item — click a folder to drill in", treemap);

    let junk = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Row(w_full, items_center, justify_between, gap: t.space.sm, wrap, children: [
                Text("Regenerable build/dependency folders", color: c.text_muted, size: t.type_scale.small),
                Row(gap: t.space.sm, children: [
                    Button("Select all", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: ACT_SELECT_ALL),
                    Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: ACT_SELECT_NONE),
                    Button(
                        format!("Move {n_sel} to Trash ({})", format_bytes(sel_bytes)),
                        variant: ButtonVariant::Danger,
                        size: ControlSize::Sm,
                        disabled: n_sel == 0,
                        on_click: ACT_TRASH_OPEN,
                    ),
                ]),
            ]),
            if r.junk.is_empty() {
                Text("No junk folders found here.", color: c.text_muted, size: t.type_scale.small)
            } else {
                // Only the visible rows are built; a home scan can find thousands of junk dirs.
                VirtualList(r.junk.len(), JUNK_ROW_H, 240.0, SCROLL_JUNK, |a: &mut UiArena, t: &EayTheme, i: usize| {
                    let j = &r.junk[i];
                    ui!(a, t =>
                        Container(h: JUNK_ROW_H, w_full, child: Checkbox(
                            if app.selected.contains(&j.path) { CheckboxState::Checked } else { CheckboxState::Unchecked },
                            label: rel(&j.path),
                            description: format!("{} · {}", j.kind.label(), format_bytes(j.bytes)),
                            anim_id: i as u64,
                            on_click: ACT_JUNK_BASE + i as u64,
                        ))
                    )
                })
            }
        ])
    );
    let junk = card(arena, "Junk", junk);

    let files = ui!(arena, t =>
        ScrollArea(SCROLL_FILES, 240.0, children: [
            for f in &r.largest_files {
                Row(w_full, justify_between, gap: t.space.md, children: [
                    Text(rel(&f.path), size: t.type_scale.small, family: Mono, no_wrap: true),
                    Text(format_bytes(f.bytes), size: t.type_scale.small, color: c.text_muted),
                ])
            }
        ])
    );
    let files = card(arena, "Largest files", files);

    ui!(arena, t =>
        Column(w_full, gap: t.space.lg, children: [
            if let Some(msg) = notice {
                Text(msg, color: c.success)
            }
            Row(w_full, gap: t.space.md, wrap, children: [
                StatTile("Total size", format_bytes(r.total_bytes)),
                StatTile("Files", r.file_count.to_string()),
                StatTile("Folders", r.dir_count.to_string()),
                StatTile(
                    "Reclaimable junk",
                    format_bytes(junk_total),
                    tag: (format!("{} folders", r.junk.len()), BadgeTone::Warning),
                ),
            ]),
            treemap,
            junk,
            files,
        ])
    )
}

fn selection(app: &SweepApp, r: &ScanReport) -> (usize, u64) {
    r.junk
        .iter()
        .filter(|j| app.selected.contains(&j.path))
        .fold((0, 0), |(n, b), j| (n + 1, b + j.bytes))
}

fn root_label(p: &std::path::Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}
