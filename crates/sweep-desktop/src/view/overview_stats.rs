//! Overview header: space hero with composition bar, junk call-to-action, counts and the
//! last scan's performance (kept after the live scan view is gone).

use super::plural;
use crate::worker::ScanRun;
use crate::*;
use eayui_components::{
    Button, ButtonVariant, Chart, ChartKind, ChartPoint, ControlSize, Icon, IconKind,
    RollingNumber, ui,
};
use eayui_core::{
    BorderRadius, BorderSides, BoxDecoration, EayTheme, FontWeight, Gradient, NodeId, Rgba, UiArena,
};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

/// Fixed height of the composition bar.
const BAR_H: f32 = 10.0;
/// Categories shown in the bar legend; the rest fold into "Other".
const LEGEND: usize = 5;

/// `bytes` as a number, decimals and unit for an odometer (`1.4`, 1, `" GB"`).
pub fn scaled(bytes: u64) -> (f64, u8, &'static str) {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB * 1024.0 {
        (b / (GB * 1024.0), 2, " TB")
    } else if b >= GB {
        (b / GB, 1, " GB")
    } else if b >= 100.0 * 1024.0 * 1024.0 {
        (b / (1024.0 * 1024.0), 0, " MB")
    } else if b >= 1024.0 * 1024.0 {
        (b / (1024.0 * 1024.0), 1, " MB")
    } else {
        (b / 1024.0, 0, " KB")
    }
}

/// `1m 05s` / `12.3s` / `850ms`.
pub fn duration_label(d: std::time::Duration) -> String {
    let s = d.as_secs_f64();
    if s >= 60.0 {
        format!("{}m {:02}s", d.as_secs() / 60, d.as_secs() % 60)
    } else if s >= 1.0 {
        format!("{s:.1}s")
    } else {
        format!("{}ms", d.as_millis())
    }
}

/// `12.4k` / `1.2M` style count for rates.
pub fn compact(n: f64) -> String {
    if n >= 1_000_000.0 {
        format!("{:.1}M", n / 1_000_000.0)
    } else if n >= 1_000.0 {
        format!("{:.1}k", n / 1_000.0)
    } else {
        format!("{n:.0}")
    }
}

/// Surface with a faint diagonal wash of `tint`, so cards read as distinct objects.
fn tinted(t: &EayTheme, tint: Rgba) -> BoxDecoration {
    let c = &t.colors;
    BoxDecoration::new()
        .gradient(Gradient::linear(
            135.0,
            tint.with_alpha(0.10),
            c.surface.with_alpha(0.0),
        ))
        .color(c.surface)
        .border(BorderSides::all(1.0, c.border))
        .border_radius(BorderRadius::all(t.radius.lg))
}

/// Round icon chip used at the top of every tile.
fn chip(arena: &mut UiArena, t: &EayTheme, icon: IconKind, tint: Rgba) -> NodeId {
    ui!(arena, t =>
        Container(
            w: 32.0,
            h: 32.0,
            rounded: t.radius.md,
            bg: tint.with_alpha(0.16),
            items_center,
            justify_center,
            child: Icon(icon, size: 16.0, color: tint)
        )
    )
}

pub fn view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let hero = hero(app, r, arena, t);
    let junk = junk(r, arena, t);
    let files = count_tile(
        arena,
        t,
        IconKind::File,
        t.colors.info,
        "Files",
        2,
        r.file_count,
        format!("avg {}", format_bytes(r.total_bytes / r.file_count.max(1))),
    );
    let dirs = count_tile(
        arena,
        t,
        IconKind::Folder,
        t.colors.chart[2 % t.colors.chart.len()],
        "Folders",
        3,
        r.dir_count,
        format!(
            "{:.1} files per folder",
            r.file_count as f64 / r.dir_count.max(1) as f64
        ),
    );
    let run = app
        .worker
        .last_run(&app.root)
        .map(|run| scan_run(&run, arena, t));
    ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Row(w_full, gap: t.space.md, wrap, items_stretch, children: [
                Container(grow: 2.0, basis: 0.0, min_w: 360.0, child: hero),
                Container(grow: 1.0, basis: 0.0, min_w: 240.0, child: junk),
            ]),
            Row(w_full, gap: t.space.md, wrap, items_stretch, children: [
                Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: files),
                Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: dirs),
                if let Some(run) = run {
                    Container(grow: 2.0, basis: 0.0, min_w: 340.0, child: run)
                }
            ]),
        ])
    )
}

/// Total size, a stacked bar of file categories with legend, and share of the drive.
fn hero(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let palette = &c.chart;
    let (value, decimals, unit) = scaled(r.total_bytes);
    let big = RollingNumber::new(1, value)
        .decimals(decimals)
        .suffix(unit)
        .size(40.0)
        .color(c.text)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let folder = super::root_label(&r.root);

    let total = r.total_bytes.max(1) as f32;
    let mut cats: Vec<_> = r.categories.iter().filter(|x| x.bytes > 0).collect();
    cats.sort_by_key(|x| std::cmp::Reverse(x.bytes));
    let colour = |i: usize| palette[i % palette.len()];
    let segments: Vec<NodeId> = cats
        .iter()
        .enumerate()
        .map(|(i, cat)| {
            let share = cat.bytes as f32 / total;
            ui!(arena, t => Container(grow: share.max(0.004), basis: 0.0, h: BAR_H, bg: colour(i)))
        })
        .collect();
    let legend: Vec<NodeId> = cats
        .iter()
        .take(LEGEND)
        .enumerate()
        .map(|(i, cat)| {
            let pct = format!("{:.0}%", cat.bytes as f32 / total * 100.0);
            ui!(arena, t =>
                Row(gap: 6.0, items_center, children: [
                    Container(w: 8.0, h: 8.0, rounded: 4.0, bg: colour(i)),
                    Text(cat.category.label(), size: t.type_scale.caption, color: c.text_secondary, no_wrap: true),
                    Text(pct, size: t.type_scale.caption, weight: SemiBold, no_wrap: true),
                ])
            )
        })
        .collect();

    // Share of the drive this folder lives on (longest mount prefix wins).
    let drive = app
        .drives
        .iter()
        .filter(|d| r.root.starts_with(&d.mount) && d.total > 0)
        .max_by_key(|d| d.mount.components().count());
    let drive_line = drive.map(|d| {
        let pct = r.total_bytes as f32 / d.total as f32 * 100.0;
        let used = d.used() as f32 / d.total as f32;
        let mine = (r.total_bytes as f32 / d.total as f32).min(used);
        let text = format!(
            "{pct:.1}% of {} · {} free",
            d.label,
            format_bytes(d.available)
        );
        // Drive bar: this folder (accent), rest of used space (muted), free (track).
        ui!(arena, t =>
            Column(w_full, gap: 6.0, children: [
                Row(w_full, h: 6.0, rounded: 3.0, clip, bg: c.hover, children: [
                    Container(grow: mine.max(0.002), basis: 0.0, h: 6.0, bg: c.accent),
                    Container(grow: (used - mine).max(0.0), basis: 0.0, h: 6.0, bg: c.border_strong),
                    Container(grow: (1.0 - used).max(0.0), basis: 0.0, h: 6.0),
                ]),
                Text(text, size: t.type_scale.caption, color: c.text_muted),
            ])
        )
    });

    let chip = chip(arena, t, IconKind::HardDrive, c.accent);
    ui!(arena, t =>
        Column(
            w_full,
            h_full,
            p: t.space.lg,
            gap: t.space.md,
            justify_between,
            decoration: tinted(t, c.accent),
            children: [
                Row(w_full, gap: t.space.sm, items_center, children: [
                    chip,
                    Column(gap: 2.0, children: [
                        Text("Space used", size: t.type_scale.caption, color: c.text_muted),
                        Text(folder, size: t.type_scale.small, weight: SemiBold, no_wrap: true),
                    ]),
                ]),
                big,
                Column(w_full, gap: t.space.sm, children: [
                    Row(w_full, h: BAR_H, rounded: BAR_H / 2.0, clip, gap: 2.0, children: [
                        for s in segments { s }
                    ]),
                    Row(w_full, gap: t.space.md, wrap, children: [
                        for l in legend { l }
                    ]),
                ]),
                if let Some(d) = drive_line { d }
            ]
        )
    )
}

/// Reclaimable junk with a direct way to the Junk page.
fn junk(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let bytes: u64 = r.junk.iter().map(|j| j.bytes).sum();
    let clean = r.junk.is_empty();
    let tint = if clean { c.success } else { c.warning };
    let (value, decimals, unit) = scaled(bytes);
    let big = RollingNumber::new(4, value)
        .decimals(decimals)
        .suffix(unit)
        .size(34.0)
        .color(tint)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let share = bytes as f64 / r.total_bytes.max(1) as f64 * 100.0;
    let sub = if clean {
        "Nothing regenerable found here.".to_string()
    } else {
        format!(
            "{} · {share:.0}% of this folder",
            plural(r.junk.len() as u64, "folder")
        )
    };
    let chip = chip(
        arena,
        t,
        if clean {
            IconKind::ShieldCheck
        } else {
            IconKind::Sparkles
        },
        tint,
    );
    let cta = (!clean).then(|| {
        ui!(arena, t =>
            Button("Review junk", variant: ButtonVariant::Primary, size: ControlSize::Sm,
                on_click: msg(ACT_PAGE_BASE + PAGE_JUNK as u64))
        )
    });
    ui!(arena, t =>
        Column(
            w_full,
            h_full,
            p: t.space.lg,
            gap: t.space.sm,
            justify_between,
            decoration: tinted(t, tint),
            children: [
                Row(w_full, gap: t.space.sm, items_center, children: [
                    chip,
                    Text("Reclaimable junk", size: t.type_scale.caption, color: c.text_muted),
                ]),
                big,
                Text(sub, size: t.type_scale.caption, color: c.text_secondary),
                if let Some(b) = cta { b }
            ]
        )
    )
}

#[allow(clippy::too_many_arguments)]
fn count_tile(
    arena: &mut UiArena,
    t: &EayTheme,
    icon: IconKind,
    tint: Rgba,
    label: &'static str,
    key: u64,
    n: u64,
    foot: String,
) -> NodeId {
    let c = &t.colors;
    let big = RollingNumber::new(key, n as f64)
        .size(28.0)
        .weight(FontWeight::Bold)
        .build(arena, t);
    let chip = chip(arena, t, icon, tint);
    ui!(arena, t =>
        Column(
            w_full,
            h_full,
            p: t.space.md,
            gap: t.space.sm,
            justify_between,
            decoration: tinted(t, tint),
            children: [
                Row(gap: t.space.sm, items_center, children: [
                    chip,
                    Text(label, size: t.type_scale.caption, color: c.text_muted),
                ]),
                big,
                Text(foot, size: t.type_scale.caption, color: c.text_secondary),
            ]
        )
    )
}

/// Duration, peak and average speed, and the speed curve of the last finished scan.
fn scan_run(run: &ScanRun, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let fig = |label: &'static str, value: String, colour: Rgba, arena: &mut UiArena| {
        ui!(arena, t =>
            Column(gap: 2.0, children: [
                Text(label, size: t.type_scale.caption, color: c.text_muted, no_wrap: true),
                Text(value, size: t.type_scale.label, weight: Bold, color: colour, no_wrap: true),
            ])
        )
    };
    let figs = [
        fig("Duration", duration_label(run.elapsed), c.text, arena),
        fig(
            "Peak",
            format!("{}/s", compact(run.peak_rate)),
            c.accent,
            arena,
        ),
        fig(
            "Average",
            format!("{}/s", compact(run.avg_rate)),
            c.text,
            arena,
        ),
        fig("Entries", compact(run.entries as f64), c.text, arena),
    ];
    // Needs two points for a line; a very short scan has no curve to show.
    let curve = (run.speed.len() >= 2).then(|| {
        let points: Vec<ChartPoint> = run
            .speed
            .iter()
            .enumerate()
            .map(|(i, v)| ChartPoint::new(format!("{i}"), *v).color(c.accent))
            .collect();
        Chart::new(points)
            .kind(ChartKind::Area)
            .size(260.0, 64.0)
            .framed(false)
            .show_legend(false)
            .build(arena, t)
    });
    let chip = chip(arena, t, IconKind::Zap, c.accent);
    ui!(arena, t =>
        Column(
            w_full,
            h_full,
            p: t.space.md,
            gap: t.space.sm,
            justify_between,
            decoration: tinted(t, c.info),
            children: [
                Row(w_full, gap: t.space.sm, items_center, children: [
                    chip,
                    Text("Last scan", size: t.type_scale.caption, color: c.text_muted),
                ]),
                Row(w_full, gap: t.space.lg, items_end, justify_between, wrap, children: [
                    Row(gap: t.space.lg, wrap, children: [
                        for f in figs { f }
                    ]),
                    if let Some(cv) = curve { cv }
                ]),
            ]
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn formats_units_durations_and_rates() {
        assert_eq!(scaled(5 * 1024 * 1024), (5.0, 1, " MB"));
        assert_eq!(scaled(300 * 1024 * 1024), (300.0, 0, " MB"));
        assert_eq!(scaled(512 * 1024), (512.0, 0, " KB"));
        assert_eq!(scaled(3 * 1024 * 1024 * 1024).2, " GB");
        assert_eq!(scaled(2 * 1024u64.pow(4)).2, " TB");
        assert_eq!(duration_label(Duration::from_millis(850)), "850ms");
        assert_eq!(duration_label(Duration::from_millis(12_300)), "12.3s");
        assert_eq!(duration_label(Duration::from_secs(65)), "1m 05s");
        assert_eq!(compact(950.0), "950");
        assert_eq!(compact(12_400.0), "12.4k");
        assert_eq!(compact(1_200_000.0), "1.2M");
    }
}
