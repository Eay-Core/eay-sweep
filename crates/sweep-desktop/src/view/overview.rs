use super::{card, fda_banner, fmt_count, plural, rel};
use crate::ACT_DRILL_BASE;
use eayui_components::{BadgeTone, StatTile, TreemapCanvas, TreemapItem, TreemapTone, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const TREEMAP_CELLS: usize = 24;
const LIST_ROWS: usize = 12;
const LANGUAGES: usize = 8;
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
                // Fixed width: otherwise the wrapped text is measured narrow and stretches the card.
                Container(w: map_w, child: Text(
                    "Library is mostly app data and caches managed by macOS and your apps; prefer cleaning it from inside those apps.",
                    color: c.text_muted,
                    size: t.type_scale.caption,
                ))
            }
        ])
    );
    let treemap = card(arena, t, "Space by item — click to drill in", treemap);

    let total = r.total_bytes.max(1) as f32;
    let bar_w = 64.0;
    let list = ui!(arena, t =>
        Column(w_full, gap: 0.0, children: [
            for (i, s) in r.children.iter().take(LIST_ROWS).enumerate() {
                let frac = s.bytes as f32 / total;
                Row(w_full, items_center, gap: t.space.sm, px: t.space.xs, py: 5.0, rounded: t.radius.md, hover_bg: c.hover, on_click: ACT_DRILL_BASE + i as u64, children: [
                    Container(grow: 1.0, min_w: 0.0, child: Text(rel(r, &s.path), size: t.type_scale.small, no_wrap: true)),
                    Container(w: bar_w, h: 4.0, bg: c.border, rounded: 2.0, child:
                        Container(w: (bar_w * frac).max(2.0), h: 4.0, bg: c.accent, rounded: 2.0)
                    ),
                    Row(w: 68.0, justify_end, child: Text(format_bytes(s.bytes), size: t.type_scale.small, weight: SemiBold, no_wrap: true)),
                    Row(w: 44.0, justify_end, child: Text(format!("{:.1}%", frac * 100.0), size: t.type_scale.caption, color: c.text_muted, no_wrap: true)),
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
    let breakdown = breakdown(r, avail, arena, t);
    let unreadable = (r.unreadable_count > 0).then(|| {
        let sample: Vec<String> = r.unreadable.iter().take(4).map(|p| rel(r, p)).collect();
        let more = r.unreadable_count.saturating_sub(sample.len() as u64);
        let mut msg = format!(
            "{} couldn't be read ({}{}).",
            plural(r.unreadable_count, "folder"),
            sample.join(", "),
            if more > 0 {
                format!(", +{more} more")
            } else {
                String::new()
            }
        );
        msg += " Their size is missing from these numbers.";
        fda_banner(arena, t, &msg)
    });
    ui!(arena, t =>
        Column(w_full, gap: t.space.lg, children: [
            if let Some(b) = unreadable { b }
            stats,
            body,
            breakdown,
        ])
    )
}

/// File types by size and languages by file count, side by side when there is room.
fn breakdown(r: &ScanReport, avail: f32, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let total = r.total_bytes.max(1) as f32;
    let side_by_side = avail >= 900.0;
    let card_w = if side_by_side {
        (avail - t.space.md) / 2.0
    } else {
        avail
    } - 2.0 * t.space.md;
    let types = ui!(arena, t =>
        Column(w_full, gap: 6.0, children: [
            for cat in &r.categories {
                let frac = cat.bytes as f32 / total;
                bar_row(
                    arena, t, card_w,
                    cat.category.label(),
                    format!("{} · {}", format_bytes(cat.bytes), plural(cat.files, "file")),
                    frac,
                    c.accent,
                )
            }
        ])
    );
    let types = card(arena, t, "File types", types);

    let max_files = r.languages.first().map_or(1, |l| l.files).max(1) as f32;
    let langs = if r.languages.is_empty() {
        ui!(arena, t => Text("No source code outside dependency and build folders.", color: c.text_muted, size: t.type_scale.small))
    } else {
        ui!(arena, t =>
            Column(w_full, gap: 6.0, children: [
                for l in r.languages.iter().take(LANGUAGES) {
                    bar_row(
                        arena, t, card_w,
                        l.language.label(),
                        format!("{} · {}", plural(l.files, "file"), format_bytes(l.bytes)),
                        l.files as f32 / max_files,
                        c.success,
                    )
                }
                Text("Excludes dependency and build folders.", size: t.type_scale.caption, color: c.text_muted),
            ])
        )
    };
    let langs = card(arena, t, "Languages", langs);

    if side_by_side {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_start, children: [
                Container(grow: 1.0, basis: 0.0, child: types),
                Container(grow: 1.0, basis: 0.0, child: langs),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [types, langs]))
    }
}

/// Label, value and a proportional bar (`frac` in 0..=1).
fn bar_row(
    arena: &mut UiArena,
    t: &EayTheme,
    card_w: f32,
    label: &str,
    value: String,
    frac: f32,
    color: eayui_core::Rgba,
) -> NodeId {
    let c = &t.colors;
    let (label_w, value_w) = (110.0, 150.0);
    let bar_w = (card_w - label_w - value_w - 2.0 * t.space.sm).max(40.0);
    ui!(arena, t =>
        Row(w_full, items_center, gap: t.space.sm, children: [
            Container(w: label_w, child: Text(label, size: t.type_scale.small, no_wrap: true)),
            Container(w: bar_w, h: 6.0, bg: c.border, rounded: 3.0, child:
                Container(w: (bar_w * frac.clamp(0.0, 1.0)).max(2.0), h: 6.0, bg: color, rounded: 3.0)
            ),
            Row(w: value_w, justify_end, child: Text(value, size: t.type_scale.caption, color: c.text_muted, no_wrap: true)),
        ])
    )
}
