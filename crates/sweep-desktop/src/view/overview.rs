use super::kit::{self, ListRow};
use super::{fda_banner, fmt_count, plural, rel};
use crate::*;
use eayui_components::{
    BadgeTone, Button, ButtonVariant, ControlSize, Icon, IconKind, ItemGroup, ProgressBar,
    ProgressBarStyle, StatTile, TreemapCanvas, TreemapItem, TreemapTone, ui,
};
use eayui_core::{EayTheme, NodeId, Rgba, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const TREEMAP_CELLS: usize = 24;
const LIST_ROWS: usize = 10;
const LANGUAGES: usize = 8;
/// Inner padding of an eayui `Card` (default size).
const CARD_PAD: f32 = 16.0;
const TONES: [TreemapTone; 3] = [
    TreemapTone::Accent,
    TreemapTone::Success,
    TreemapTone::Warning,
];

/// Stats, treemap of the root's children, ranked list, and file type / language breakdown.
pub fn view(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let avail =
        (arena.viewport_width - super::SIDEBAR_W - 2.0 * t.space.sm - 2.0 * t.space.lg).max(320.0);
    let wide = avail >= 900.0;
    let map_card_w = if wide { avail * 0.6 } else { avail };

    let stats = stats(r, arena, t);
    let treemap = treemap(r, map_card_w, arena, t);
    let list = biggest(r, arena, t);
    let body = if wide {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_start, children: [
                Container(w: map_card_w, child: treemap),
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: list),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [treemap, list]))
    };
    let breakdown = breakdown(r, avail, arena, t);
    let unreadable = (r.unreadable_count > 0).then(|| {
        let sample: Vec<String> = r.unreadable.iter().take(4).map(|p| rel(r, p)).collect();
        let more = r.unreadable_count.saturating_sub(sample.len() as u64);
        let more = if more > 0 {
            format!(", +{more} more")
        } else {
            String::new()
        };
        let msg = format!(
            "{} couldn't be read ({}{more}). Their size is missing from these numbers.",
            plural(r.unreadable_count, "folder"),
            sample.join(", "),
        );
        fda_banner(arena, t, &msg)
    });
    ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            if let Some(b) = unreadable { b }
            stats,
            body,
            breakdown,
        ])
    )
}

/// Four equal-width stat tiles that wrap on narrow windows.
fn stats(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let junk_total: u64 = r.junk.iter().map(|j| j.bytes).sum();
    let (tag, tone) = if r.junk.is_empty() {
        ("none".to_string(), BadgeTone::Success)
    } else {
        (plural(r.junk.len() as u64, "folder"), BadgeTone::Warning)
    };
    ui!(arena, t =>
        Row(w_full, gap: t.space.md, wrap, children: [
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("On disk", format_bytes(r.total_bytes))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Files", fmt_count(r.file_count))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Folders", fmt_count(r.dir_count))),
            Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile(
                "Reclaimable junk",
                format_bytes(junk_total),
                tag: (tag, tone),
            )),
        ])
    )
}

fn treemap(r: &ScanReport, card_w: f32, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let map_w = card_w - 2.0 * CARD_PAD;
    let c = &t.colors;
    let is_library = |p: &std::path::Path| p.file_name().is_some_and(|n| n == "Library");
    let has_library = r.children.iter().any(|s| is_library(&s.path));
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
            let tone = if is_library(&s.path) {
                TreemapTone::Neutral
            } else {
                TONES[i % TONES.len()]
            };
            TreemapItem::new(l.as_str(), s.bytes as f64)
                .tone(tone)
                .on_click(ACT_DRILL_BASE + i as u64)
        })
        .collect();
    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            TreemapCanvas(&cells, map_w, 320.0),
            if has_library {
                // Fixed width: otherwise the wrapped text is measured narrow and stretches the card.
                Container(w: map_w, child: Text(
                    "Library (grey) is mostly app data and caches managed by macOS and your apps; clean it from inside those apps.",
                    color: c.text_muted,
                    size: t.type_scale.caption,
                ))
            }
        ])
    );
    kit::panel_w(
        arena,
        t,
        card_w,
        "Space by item",
        "Click a block to open that folder.",
        body,
    )
}

/// Largest children as clickable rows; folders drill in.
fn biggest(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let total = r.total_bytes.max(1) as f32;
    let mut rows = Vec::new();
    for (i, s) in r.children.iter().take(LIST_ROWS).enumerate() {
        // Big files are in largest_files; anything else at this level is a folder.
        let is_file = r.largest_files.iter().any(|f| f.path == s.path);
        let name = rel(r, &s.path);
        let share = format!("{:.1}% of this folder", s.bytes as f32 / total * 100.0);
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
            &share,
        );
        row.trailing = trailing;
        row.on_click = (!is_file).then_some(ACT_DRILL_BASE + i as u64);
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    let all = ui!(arena, t =>
        Button("All files", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: ACT_PAGE_BASE + PAGE_FILES as u64)
    );
    kit::panel(
        arena,
        t,
        "Biggest items",
        &format!(
            "Top {} of {}",
            LIST_ROWS.min(r.children.len()),
            plural(r.children.len() as u64, "item")
        ),
        Some(all),
        list,
    )
}

/// File types by size and languages by file count, side by side when there is room.
fn breakdown(r: &ScanReport, avail: f32, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let wide = avail >= 900.0;
    let inner = if wide {
        (avail - t.space.md) / 2.0
    } else {
        avail
    } - 2.0 * CARD_PAD;
    let total = r.total_bytes.max(1) as f32;
    let types = ui!(arena, t =>
        Column(w_full, gap: 10.0, children: [
            for cat in &r.categories {
                bar_row(
                    arena, t, inner,
                    cat.category.label(),
                    format!("{} · {}", format_bytes(cat.bytes), plural(cat.files, "file")),
                    cat.bytes as f32 / total,
                    c.accent,
                )
            }
        ])
    );
    let types = kit::panel(
        arena,
        t,
        "File types",
        "Share of the space on disk.",
        None,
        types,
    );

    let max_files = r.languages.first().map_or(1, |l| l.files).max(1) as f32;
    let langs = if r.languages.is_empty() {
        kit::empty(
            arena,
            t,
            IconKind::File,
            "No source code here",
            "Code inside dependency and build folders is not counted.",
            Vec::new(),
        )
    } else {
        ui!(arena, t =>
            Column(w_full, gap: 10.0, children: [
                for l in r.languages.iter().take(LANGUAGES) {
                    bar_row(
                        arena, t, inner,
                        l.language.label(),
                        format!("{} · {}", plural(l.files, "file"), format_bytes(l.bytes)),
                        l.files as f32 / max_files,
                        c.success,
                    )
                }
            ])
        )
    };
    let langs = kit::panel(
        arena,
        t,
        "Languages",
        "Source files, excluding dependency and build folders.",
        None,
        langs,
    );

    if wide {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_start, children: [
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: types),
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: langs),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [types, langs]))
    }
}

/// Label, a proportional [`ProgressBar`] filling the row, and a right-aligned value.
fn bar_row(
    arena: &mut UiArena,
    t: &EayTheme,
    inner_w: f32,
    label: &str,
    value: String,
    frac: f32,
    color: Rgba,
) -> NodeId {
    let c = &t.colors;
    let (label_w, value_w) = (104.0, 150.0);
    let bar_w = (inner_w - label_w - value_w - 2.0 * t.space.sm).max(40.0);
    let style = ProgressBarStyle {
        fill_bg: Some(color),
        height: Some(6.0),
        ..Default::default()
    };
    ui!(arena, t =>
        Row(w_full, items_center, gap: t.space.sm, children: [
            Container(w: label_w, child: Text(label, size: t.type_scale.small, no_wrap: true)),
            ProgressBar(bar_w, frac.clamp(0.0, 1.0), style: style),
            Row(w: value_w, justify_end, child: Text(value, size: t.type_scale.caption, color: c.text_muted, no_wrap: true)),
        ])
    )
}
