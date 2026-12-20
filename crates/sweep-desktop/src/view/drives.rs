//! Drives panel on the Overview: radial `CircularProgress` gauges for every mounted drive.

use super::kit;
use crate::*;
use eayui_components::{CircularProgress, CircularProgressStyle, Icon, IconKind, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> Option<NodeId> {
    if app.drives.is_empty() {
        return None;
    }
    let c = &t.colors;
    let mut cards = Vec::new();
    for (i, d) in app.drives.iter().enumerate() {
        let frac = (d.used() as f32 / d.total.max(1) as f32).clamp(0.0, 1.0);
        let fill = match frac {
            f if f >= 0.9 => c.danger,
            f if f >= 0.75 => c.warning,
            _ => c.accent,
        };
        let active = d.mount == app.root;
        let ring = CircularProgress::new(frac)
            .size(58.0)
            .show_label(true)
            .style(CircularProgressStyle {
                fill: Some(fill),
                track: Some(c.border),
            })
            .build(arena, t);
        let sub = format!(
            "{} free of {}",
            format_bytes(d.available),
            format_bytes(d.total)
        );
        let kind_label = if d.removable {
            "Removable volume"
        } else {
            "Mounted disk"
        };
        let card = ui!(arena, t =>
            Container(
                grow: 1.0,
                basis: 0.0,
                min_w: 220.0,
                p: t.space.md,
                rounded: t.radius.md,
                bg: if active { c.elevated } else { c.canvas },
                border: (1.0, if active { c.accent } else { c.border }),
                on_click: msg(ACT_DRIVE_BASE + i as u64),
                child: Row(w_full, gap: t.space.md, items_center, children: [
                    ring,
                    Column(grow: 1.0, min_w: 0.0, gap: 2.0, children: [
                        Row(gap: t.space.xs, items_center, children: [
                            Icon(IconKind::HardDrive, size: 14.0, color: if active { c.accent } else { c.text_muted }),
                            Text(&d.label, size: t.type_scale.small, weight: SemiBold, no_wrap: true),
                        ]),
                        Text(sub, size: t.type_scale.caption, color: c.text_muted, no_wrap: true),
                        Text(kind_label, size: t.type_scale.caption, color: c.text_secondary, no_wrap: true),
                    ]),
                ])
            )
        );
        cards.push(card);
    }

    let grid = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, children: [
            for card in cards { card }
        ])
    );
    Some(kit::panel(
        arena,
        t,
        "Drives",
        "Every mounted drive with live usage rings. Click one to scan.",
        None,
        grid,
    ))
}
