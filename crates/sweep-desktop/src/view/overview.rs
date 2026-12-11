use super::{card, fmt_count, plural, rel};
use crate::ACT_DRILL_BASE;
use eayui_components::{BadgeTone, StatTile, TreemapCanvas, TreemapItem, TreemapTone, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const TREEMAP_CELLS: usize = 24;
const LIST_ROWS: usize = 12;
const TONES: [TreemapTone; 3] = [
    TreemapTone::Accent,
    TreemapTone::Success,
    TreemapTone::Warning,
];

/// Treemap of the root's children plus a ranked, clickable list (small cells get no label).
pub fn view(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let avail =
        (arena.viewport_width - super::SIDEBAR_W - 2.0 * t.space.sm - 2.0 * t.space.lg).max(320.0);
    let side_by_side = avail >= 900.0;
    let map_w = if side_by_side { avail * 0.6 } else { avail } - 2.0 * t.space.md;
    let has_library = r
        .children
        .iter()
        .any(|s| s.path.file_name().is_some_and(|n| n == "Library"));

    let labels: Vec<String> = r
        .children
        .iter()
        .take(TREEMAP_CELLS)
        .map(|s| format!("{} · {}", rel(r, &s.path), format_bytes(s.bytes)))
        .collect();
    let cells: Vec<TreemapItem> = r
        .children
        .iter()
        .zip(&labels)
        .enumerate()
        .filter(|(_, (s, _))| s.bytes > 0)
        .map(|(i, (s, l))| {
            // Library is app/system data managed by macOS and apps: show it, but muted.
            let tone = if s.path.file_name().is_some_and(|n| n == "Library") {
                TreemapTone::Neutral
            } else {
                TONES[i % TONES.len()]
            };
            TreemapItem::new(l.as_str(), s.bytes as f64)
                .tone(tone)
                .on_click(ACT_DRILL_BASE + i as u64)
        })
        .collect();
    let treemap = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            TreemapCanvas(&cells, map_w, 300.0),
            if has_library {
                Text(
                    "Library is mostly app data and caches managed by macOS and your apps; prefer cleaning it from inside those apps.",
                    color: c.text_muted,
                    size: t.type_scale.caption,
                )
            }
        ])
    );
    let treemap = card(arena, t, "Space by item — click to drill in", treemap);

    let total = r.total_bytes.max(1) as f32;
    let bar_w = 120.0;
    let list = ui!(arena, t =>
        Column(w_full, gap: 2.0, children: [
            for (i, s) in r.children.iter().take(LIST_ROWS).enumerate() {
                let frac = s.bytes as f32 / total;
                Row(w_full, items_center, gap: t.space.sm, p: t.space.xs, rounded: t.radius.md, hover_bg: c.hover, on_click: ACT_DRILL_BASE + i as u64, children: [
                    Column(grow: 1.0, gap: 2.0, children: [
                        Text(rel(r, &s.path), size: t.type_scale.small, no_wrap: true),
                        Container(w: bar_w, h: 4.0, bg: c.border, rounded: 2.0, child:
                            Container(w: (bar_w * frac).max(2.0), h: 4.0, bg: c.accent, rounded: 2.0)
                        ),
                    ]),
                    Column(items_end, children: [
                        Text(format_bytes(s.bytes), size: t.type_scale.small, weight: SemiBold),
                        Text(format!("{:.1}%", frac * 100.0), size: t.type_scale.caption, color: c.text_muted),
                    ]),
                ])
            }
        ])
    );
    let list = card(arena, t, "Biggest items", list);

    let junk_total: u64 = r.junk.iter().map(|j| j.bytes).sum();
    let stats = ui!(arena, t =>
        Row(w_full, gap: t.space.md, wrap, children: [
            StatTile("On disk", format_bytes(r.total_bytes)),
            StatTile("Files", fmt_count(r.file_count)),
            StatTile("Folders", fmt_count(r.dir_count)),
            StatTile(
                "Reclaimable junk",
                format_bytes(junk_total),
                tag: (plural(r.junk.len() as u64, "folder"), BadgeTone::Warning),
            ),
        ])
    );
    let body = if side_by_side {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_start, children: [
                Container(w: avail * 0.6, child: treemap),
                Container(grow: 1.0, child: list),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [treemap, list]))
    };
    ui!(arena, t => Column(w_full, gap: t.space.lg, children: [stats, body]))
}
