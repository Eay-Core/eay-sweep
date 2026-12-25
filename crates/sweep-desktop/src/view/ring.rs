//! The ring of the biggest folders. It grows while a scan runs, and glides to the Overview when
//! the scan ends. Nothing in it moves by itself: only new sizes change it.

use super::overview_stats::share_label;
use crate::worker::SHOWN;
use crate::*;
use eayui_components::ui;
use eayui_core::{Easing, EayTheme, GpuShape, NodeId, Rgba, UiArena, div};
use std::f32::consts::{FRAC_PI_2, TAU};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const KEY: u64 = 0x5EE9_0001;
/// Thickness as a share of the radius.
const HOLE: f32 = 0.74;

/// Neighbours stay apart for colour-blind eyes too, so the order counts.
const DARK: [u32; SHOWN] = [0xC98A3C, 0x3F87E0, 0x3FA672, 0x8F6FF0, 0xC9634A];
const LIGHT: [u32; SHOWN] = [0xB45309, 0x2563EB, 0x15803D, 0x7C3AED, 0xBE123C];

/// The colour of the folder at `place`.
pub fn colour(place: usize, dark: bool) -> Rgba {
    Rgba::hex(if dark { DARK } else { LIGHT }[place % SHOWN])
}

/// The folders of `r` in the ring, in the places they had during the scan.
pub fn places(app: &SweepApp, r: &ScanReport) -> Vec<(PathBuf, u64)> {
    let size = |p: &PathBuf| r.children.iter().find(|c| c.path == *p).map(|c| c.bytes);
    let of_scan: Vec<_> = app
        .worker
        .last_run(&app.root)
        .iter()
        .flat_map(|run| &run.folders)
        .filter_map(|p| Some((p.clone(), size(p)?)))
        .collect();
    if !of_scan.is_empty() {
        return of_scan;
    }
    let biggest = r.children.iter().take(SHOWN).filter(|c| c.bytes > 0);
    biggest.map(|c| (c.path.clone(), c.bytes)).collect()
}

/// The ring in a square of `size`, with `centre` in its hole.
pub fn ring(
    folders: &[(PathBuf, u64)],
    total: u64,
    size: f32,
    centre: Option<NodeId>,
    dark: bool,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let now = arena.animate_tween(KEY, size, 0.45, Easing::EaseOutQuart);
    let mut arc = |start: f32, sweep: f32, gap: f32, color: Rgba| {
        div()
            .absolute()
            .inset(Some(-now / 2.0), None, None, Some(-now / 2.0))
            .w(now)
            .h(now)
            .bg(color)
            .gpu_shape(GpuShape::Arc {
                inner_ratio: HOLE,
                start_rad: start,
                sweep_rad: sweep,
                gap_px: gap,
                rounded_caps: false,
            })
            .build(arena)
    };
    // What is not a shown folder is this track.
    let mut arcs = vec![arc(0.0, TAU, 0.0, c.border_strong)];
    let mut at = -FRAC_PI_2;
    for (place, (_, bytes)) in folders.iter().enumerate() {
        let sweep = *bytes as f32 / total.max(1) as f32 * TAU;
        if sweep > 0.02 {
            arcs.push(arc(at, sweep, 2.0, colour(place, dark)));
        }
        at += sweep;
    }
    // A point in the middle, so that rings of any size glide from centre to centre.
    let middle = div()
        .absolute()
        .inset(Some(size / 2.0), None, None, Some(size / 2.0))
        .w(0.0)
        .h(0.0)
        .layout_key(KEY)
        .children(arcs)
        .build(arena);
    let mut square = div().w(size).h(size).shrink(0.0).child(middle);
    if let Some(centre) = centre {
        let centre = ui!(arena, t => Container(w: size, h: size, items_center, justify_center, child: centre));
        square = square.child(centre);
    }
    square.build(arena)
}

/// The folders of the ring by name, with their size and share, and what is left. In the order of
/// the ring while it grows, `by_size` when it is done.
pub fn legend(
    folders: &[(PathBuf, u64)],
    total: u64,
    by_size: bool,
    dark: bool,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let named: u64 = folders.iter().map(|(_, b)| b).sum();
    let mut lines: Vec<(Rgba, String, u64)> = folders
        .iter()
        .enumerate()
        .map(|(place, (path, bytes))| (colour(place, dark), super::root_label(path), *bytes))
        .collect();
    if by_size {
        lines.sort_by_key(|(_, _, bytes)| std::cmp::Reverse(*bytes));
    }
    if total > named {
        lines.push((c.border_strong, "Everything else".into(), total - named));
    }
    let lines: Vec<NodeId> = lines
        .into_iter()
        .map(|(color, name, bytes)| {
            let share = share_label(bytes as f32 / total.max(1) as f32);
            ui!(arena, t =>
                Row(w_full, h: 20.0, gap: t.space.sm, items_center, children: [
                    Container(w: 8.0, h: 8.0, rounded: 4.0, bg: color),
                    Container(grow: 1.0, basis: 0.0, min_w: 0.0, child:
                        Text(name, size: t.type_scale.small, max_lines: 1)
                    ),
                    Text(format_bytes(bytes), size: t.type_scale.small, family: Mono, color: c.text_secondary, no_wrap: true),
                    Container(w: 40.0, items_end, child:
                        Text(share, size: t.type_scale.small, family: Mono, color: c.text_muted, no_wrap: true)
                    ),
                ])
            )
        })
        .collect();
    ui!(arena, t => Column(w_full, gap: 2.0, children: [ for l in lines { l } ]))
}
