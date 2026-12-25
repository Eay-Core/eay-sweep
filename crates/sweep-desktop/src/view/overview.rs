use super::icons;
use super::kit;
use super::{fda_banner, plural, rel};
use crate::*;
use eayui_components::{
    BarList, BarListItem, BarPlacement, Button, ButtonVariant, Chart, ChartKind, ChartPoint,
    ChipItem, Chips, ControlSize, Icon, IconKind, TreemapCanvas, TreemapItem, TreemapTone, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const TREEMAP_CELLS: usize = 24;
const LIST_ROWS: usize = 10;
const LANGUAGES: usize = 8;
/// Inner padding of an eayui `Card` (default size).
const CARD_PAD: f32 = 16.0;
const TONES: [TreemapTone; 6] = [
    TreemapTone::Accent,
    TreemapTone::Info,
    TreemapTone::Violet,
    TreemapTone::Success,
    TreemapTone::Warning,
    TreemapTone::Danger,
];

/// Stats, treemap of the root's children, ranked list, and file type / language breakdown.
pub fn view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let avail = super::page_width(arena, t).max(320.0);
    let wide = avail >= 900.0;
    let map_card_w = if wide { avail * 0.62 } else { avail };
    let treemap_h = (arena.viewport_height * 0.44).clamp(320.0, 520.0);
    let list_rows = if arena.viewport_height >= 920.0 {
        12
    } else {
        LIST_ROWS
    };

    let stats = super::overview_stats::view(app, r, arena, t);
    let places = super::ring::places(app, r);
    let treemap = treemap(r, &places, app.dark_mode, map_card_w, treemap_h, arena, t);
    let list = biggest(r, list_rows, arena, t);
    let body = if wide {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_stretch, children: [
                Container(w: map_card_w, child: treemap),
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: list),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [treemap, list]))
    };
    let growth = super::growth::view(app, r, arena, t);
    let breakdown = breakdown(app, r, avail, arena, t);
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
        // With access, these are folders that only the system may open.
        if cfg!(target_os = "macos")
            && (app.prefs.hide_access_banner || crate::full_disk_access())
        {
            return ui!(arena, t => Text(msg, size: t.type_scale.caption, color: t.colors.text_muted));
        }
        fda_banner(arena, t, &msg, true)
    });
    ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            if let Some(b) = unreadable { b }
            stats,
            if let Some(g) = growth { g }
            body,
            breakdown,
        ])
    )
}

fn treemap(
    r: &ScanReport,
    places: &[(PathBuf, u64)],
    dark: bool,
    card_w: f32,
    map_h: f32,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let map_w = card_w - 2.0 * CARD_PAD;
    let c = &t.colors;
    let is_library = |p: &std::path::Path| p.file_name().is_some_and(|n| n == "Library");
    let has_library = r.children.iter().any(|s| is_library(&s.path));
    let total = r.total_bytes.max(1) as f32;
    let labels: Vec<(String, String, String)> = r
        .children
        .iter()
        .take(TREEMAP_CELLS)
        .map(|s| {
            (
                rel(r, &s.path),
                format_bytes(s.bytes),
                format!("{:.1}%", s.bytes as f32 / total * 100.0),
            )
        })
        .collect();
    let cells: Vec<TreemapItem> = r
        .children
        .iter()
        .zip(&labels)
        .enumerate()
        .filter(|(_, (s, _))| s.bytes > 0)
        .map(|(i, (s, (name, val, pct)))| {
            // Library is app/system data managed by macOS and apps: show it, but muted.
            let tone = if is_library(&s.path) {
                TreemapTone::Neutral
            } else {
                TONES[i % TONES.len()]
            };
            let item = TreemapItem::new(name.as_str(), s.bytes as f64)
                .value_label(val.as_str())
                .delta(pct.as_str())
                .tone(tone)
                .on_click(msg(ACT_DRILL_BASE + i as u64));
            // The same colour as in the ring above.
            match places.iter().position(|(p, _)| *p == s.path) {
                Some(place) => item.color(super::ring::colour(place, dark)),
                None => item,
            }
        })
        .collect();
    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            TreemapCanvas(&cells, map_w, map_h),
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
        "Click a block to open it.",
        body,
    )
}

/// Largest children with their share: a folder opens, a file is shown in the Explorer.
pub fn biggest(r: &ScanReport, limit: usize, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let rows = r.children.iter().take(limit).map(|s| {
        let icon = if s.is_file {
            icons::file_icon(&s.path).0
        } else {
            IconKind::Folder
        };
        BarListItem::new(rel(r, &s.path), s.bytes as f64)
            .icon(icon)
            .value(format_bytes(s.bytes))
    });
    let list = BarList::new(rows)
        .total(r.total_bytes.max(1) as f64)
        .percent(true)
        .placement(BarPlacement::Behind)
        .on_select(|i| msg(ACT_DRILL_BASE + i as u64))
        .build(arena, t);
    let all = ui!(arena, t =>
        Button("All files", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_PAGE_BASE + PAGE_FILES as u64))
    );
    kit::panel(
        arena,
        t,
        "Biggest items",
        &format!(
            "Top {} of {}",
            limit.min(r.children.len()),
            plural(r.children.len() as u64, "item")
        ),
        Some(all),
        list,
    )
}

/// File types interactive GPU chart (`Donut | Pie | Radial | Bar`) and languages GPU Bar chart.
fn breakdown(
    app: &SweepApp,
    r: &ScanReport,
    avail: f32,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let wide = avail >= 900.0;
    let inner = if wide {
        (avail - t.space.md) / 2.0
    } else {
        avail
    } - 2.0 * CARD_PAD;
    let palette = &t.colors.chart;

    let switcher = Chips::new(FileChartMode::ALL.iter().enumerate().map(|(idx, mode)| {
        ChipItem::new(mode.label(), app.chart_mode == *mode)
            .on_click(msg(ACT_CHART_MODE_BASE + idx as u64))
    }))
    .build(arena, t);

    let type_points: Vec<ChartPoint> = r
        .categories
        .iter()
        .enumerate()
        .filter(|(_, cat)| cat.bytes > 0)
        .map(|(i, cat)| {
            ChartPoint::new(
                cat.category.label(),
                (cat.bytes as f64 / 1_048_576.0) as f32,
            )
            .color(palette[i % palette.len()])
        })
        .collect();
    let total_label = format_bytes(r.total_bytes);
    let kind = match app.chart_mode {
        FileChartMode::Donut => ChartKind::Donut,
        FileChartMode::Pie => ChartKind::Pie,
        FileChartMode::Radial => ChartKind::Radial,
        FileChartMode::Bar => ChartKind::Bar,
    };
    let chart_h = (arena.viewport_height * 0.30).clamp(260.0, 380.0);
    let types_body = if type_points.is_empty() {
        kit::empty(
            arena,
            t,
            IconKind::PieChart,
            "No files indexed",
            "Scan a non-empty folder to visualize category share.",
            Vec::new(),
        )
    } else {
        let mut chart = Chart::new(type_points)
            .kind(kind)
            .value_suffix(" MB")
            .show_legend(!matches!(app.chart_mode, FileChartMode::Bar))
            .legend_bottom(true)
            .size(inner.max(240.0), chart_h)
            .framed(false);
        if matches!(app.chart_mode, FileChartMode::Donut | FileChartMode::Radial) {
            chart = chart.center_metric(total_label.as_str(), "On disk");
        }
        if matches!(app.chart_mode, FileChartMode::Bar) {
            chart = chart.show_values(true).show_grid(true);
        }
        chart.build(arena, t)
    };
    let types = kit::panel(
        arena,
        t,
        "File types",
        "What kind of files take the space.",
        Some(switcher),
        types_body,
    );

    let lang_points: Vec<ChartPoint> = r
        .languages
        .iter()
        .take(LANGUAGES)
        .map(|l| {
            let (_icon, color) = icons::language_icon(l.language);
            ChartPoint::new(l.language.label(), l.files as f32).color(color)
        })
        .collect();
    let langs = if lang_points.is_empty() {
        kit::empty(
            arena,
            t,
            IconKind::Code,
            "No source code here",
            "Code inside dependency and build folders is not counted.",
            Vec::new(),
        )
    } else {
        let pills: Vec<NodeId> = r
            .languages
            .iter()
            .take(LANGUAGES)
            .map(|l| {
                let (icon, color) = icons::language_icon(l.language);
                let label = l.language.label();
                let count = format!("{}", l.files);
                ui!(arena, t =>
                    Container(
                        px: 8.0,
                        py: 4.0,
                        rounded: t.radius.md,
                        bg: c.canvas,
                        border: (1.0, c.border),
                        child: Row(gap: 6.0, items_center, children: [
                            Icon(icon, size: 14.0, color: color),
                            Text(label, size: t.type_scale.caption, weight: Medium, no_wrap: true),
                            Text(count, size: t.type_scale.caption, color: c.text_muted, no_wrap: true),
                        ])
                    )
                )
            })
            .collect();
        let chart = Chart::new(lang_points)
            .kind(ChartKind::Bar)
            .show_values(true)
            .show_grid(true)
            .size(inner.max(240.0), (chart_h - 40.0).max(220.0))
            .framed(false)
            .build(arena, t);
        ui!(arena, t =>
            Column(w_full, gap: t.space.sm, children: [
                Row(w_full, gap: t.space.xs, wrap, children: [
                    for pill in pills { pill }
                ]),
                chart,
            ])
        )
    };
    let langs = kit::panel(
        arena,
        t,
        "Languages",
        "Top source languages by file count.",
        None,
        langs,
    );

    if wide {
        ui!(arena, t =>
            Row(w_full, gap: t.space.md, items_stretch, children: [
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: types),
                Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: langs),
            ])
        )
    } else {
        ui!(arena, t => Column(w_full, gap: t.space.md, children: [types, langs]))
    }
}
