//! Dedicated full-width interactive GPU storage map powered by `eayui 0.20.0`'s
//! upgraded `TreemapCanvas` (7 semantic tones, subtitles, values, and share badges).

use super::kit::{self, ListRow};
use super::{plural, rel};
use crate::*;
use eayui_components::{
    BadgeTone, Button, ButtonVariant, ControlSize, Icon, IconKind, ItemGroup, StatTile,
    TreemapCanvas, TreemapItem, TreemapTone, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const CARD_PAD: f32 = 16.0;
const TONES: [TreemapTone; 6] = [
    TreemapTone::Accent,
    TreemapTone::Info,
    TreemapTone::Violet,
    TreemapTone::Success,
    TreemapTone::Warning,
    TreemapTone::Danger,
];

pub fn view(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let avail =
        (arena.viewport_width - super::SIDEBAR_W - 2.0 * t.space.sm - 2.0 * t.space.lg).max(360.0);
    let map_w = (avail - 2.0 * CARD_PAD).max(280.0);
    let map_h = (arena.viewport_height - 340.0).clamp(360.0, 620.0);
    let total = r.total_bytes.max(1) as f32;

    let top_child = r.children.first();
    let top_name = top_child
        .map(|s| rel(r, &s.path))
        .unwrap_or_else(|| "Empty".into());
    let top_size = top_child.map_or(0, |s| s.bytes);
    let junk_total: u64 = r.junk.iter().map(|j| j.bytes).sum();

    let stats = ui!(arena, t =>
        Row(w_full, gap: t.space.md, wrap, children: [
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("On disk", format_bytes(r.total_bytes))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Largest block", format_bytes(top_size), tag: (top_name, BadgeTone::Info))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Reclaimable junk", format_bytes(junk_total), tag: (plural(r.junk.len() as u64, "folder"), if r.junk.is_empty() { BadgeTone::Success } else { BadgeTone::Warning }))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Entries", plural(r.children.len() as u64, "item"))),
        ])
    );

    let meta: Vec<(String, String, String, bool)> = r
        .children
        .iter()
        .take(40)
        .map(|s| {
            let is_file = r.largest_files.iter().any(|f| f.path == s.path);
            let share = format!("{:.1}%", s.bytes as f32 / total * 100.0);
            (rel(r, &s.path), format_bytes(s.bytes), share, is_file)
        })
        .collect();

    let cells: Vec<TreemapItem> = r
        .children
        .iter()
        .zip(&meta)
        .enumerate()
        .filter(|(_, (s, _))| s.bytes > 0)
        .map(|(i, (s, (name, val, pct, is_file)))| {
            let tone = if s.path.file_name().is_some_and(|n| n == "Library") {
                TreemapTone::Neutral
            } else {
                TONES[i % TONES.len()]
            };
            let mut item = TreemapItem::new(name.as_str(), s.bytes as f64)
                .value_label(val.as_str())
                .delta(pct.as_str())
                .subtitle(if *is_file { "File" } else { "Folder" })
                .tone(tone);
            if !is_file {
                item = item.on_click(msg(ACT_DRILL_BASE + i as u64));
            }
            item
        })
        .collect();

    let map_body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            TreemapCanvas(&cells, map_w, map_h),
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Text(
                    "Rendered on the GPU via eayui TreemapCanvas. Click any folder block to drill inside.",
                    color: c.text_muted,
                    size: t.type_scale.caption,
                ),
                Container(grow: 1.0, min_w: 0.0),
                Button("Open in Explorer", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::FolderOpen, on_click: msg(ACT_MAP_OPEN_EXPLORER)),
            ]),
        ])
    );
    let map_panel = kit::panel_w(
        arena,
        t,
        avail,
        "Interactive GPU Treemap",
        &format!(
            "{} · {}",
            plural(r.children.len() as u64, "item"),
            format_bytes(r.total_bytes)
        ),
        map_body,
    );

    let mut rows = Vec::new();
    for (i, s) in r.children.iter().take(12).enumerate() {
        let is_file = r.largest_files.iter().any(|f| f.path == s.path);
        let name = rel(r, &s.path);
        let pct = format!("{:.1}% of this folder", s.bytes as f32 / total * 100.0);
        let mut trailing = vec![kit::amount(arena, t, format_bytes(s.bytes))];
        if !is_file {
            trailing.push(
                ui!(arena, t => Icon(IconKind::ChevronRight, size: 14.0, color: c.text_muted)),
            );
        }
        let mut row = ListRow::new(
            if is_file {
                IconKind::File
            } else {
                IconKind::Folder
            },
            &name,
            &pct,
        );
        row.trailing = trailing;
        row.on_click = (!is_file).then_some(ACT_DRILL_BASE + i as u64);
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    let ranked = kit::panel(
        arena,
        t,
        "Top blocks",
        "Largest immediate children in this directory.",
        None,
        list,
    );

    ui!(arena, t => Column(w_full, gap: t.space.md, children: [stats, map_panel, ranked]))
}
