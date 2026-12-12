//! Drives panel on the Overview: how full every mounted drive is, click one to scan it.

use super::kit::{self, ListRow};
use crate::*;
use eayui_components::{IconKind, ItemGroup, ProgressBar, ProgressBarStyle, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

const BAR_W: f32 = 120.0;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> Option<NodeId> {
    if app.drives.is_empty() {
        return None;
    }
    let c = &t.colors;
    let mut rows = Vec::new();
    for (i, d) in app.drives.iter().enumerate() {
        let frac = d.used() as f32 / d.total.max(1) as f32;
        let fill = match frac {
            f if f >= 0.9 => c.danger,
            f if f >= 0.75 => c.warning,
            _ => c.accent,
        };
        let style = ProgressBarStyle {
            fill_bg: Some(fill),
            height: Some(6.0),
            ..Default::default()
        };
        let desc = format!(
            "{} free of {}{}",
            format_bytes(d.available),
            format_bytes(d.total),
            if d.removable { " · removable" } else { "" }
        );
        let mut row = ListRow::new(IconKind::HardDrive, &d.label, &desc);
        row.trailing = vec![
            ui!(arena, t => ProgressBar(BAR_W, frac.clamp(0.0, 1.0), style: style)),
            kit::amount(arena, t, format!("{:.0}% used", frac * 100.0)),
        ];
        row.on_click = Some(ACT_DRIVE_BASE + i as u64);
        row.outline = d.mount == app.root;
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    Some(kit::panel(
        arena,
        t,
        "Drives",
        "Every mounted drive. Click one to scan it.",
        None,
        list,
    ))
}
