//! "What changed": folders that grew or shrank since an earlier scan.

use super::kit::{self, ListRow};
use super::{plural, rel};
use crate::*;
use eayui_components::{IconKind, ItemGroup};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const ROWS: usize = 6;

/// `None` until the folder was scanned at two different times.
pub fn view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> Option<NodeId> {
    let growth = app.worker.growth(&app.root)?;
    let since = chrono::DateTime::from_timestamp(growth.since_unix, 0)?
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d %H:%M");
    let total = signed(growth.before_bytes, growth.after_bytes);
    if growth.changes.is_empty() {
        let body = kit::empty(
            arena,
            t,
            IconKind::Check,
            "Nothing changed",
            &format!("Every folder is as big as on {since}."),
            Vec::new(),
        );
        return Some(kit::panel(arena, t, "What changed", "", None, body));
    }
    let mut rows = Vec::new();
    for (i, change) in growth.changes.iter().take(ROWS).enumerate() {
        let name = rel(r, &change.path);
        let detail = format!(
            "{} → {}",
            format_bytes(change.before),
            format_bytes(change.after)
        );
        let (icon, tint) = if change.grew() {
            (IconKind::TrendingUp, t.colors.warning)
        } else {
            (IconKind::TrendingDown, t.colors.success)
        };
        let mut row = ListRow::new(icon, &name, &detail);
        row.tint = Some(tint);
        row.trailing = vec![kit::amount(arena, t, signed(change.before, change.after))];
        // Gone folders can't be opened.
        row.on_click = (change.after > 0).then_some(ACT_GROWTH_BASE + i as u64);
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    let shown = growth.changes.len().min(ROWS);
    Some(kit::panel(
        arena,
        t,
        "What changed",
        &format!(
            "{total} since {since}. Biggest {}, click one to open it.",
            plural(shown as u64, "change")
        ),
        None,
        list,
    ))
}

/// `+1.2 GB`, `−300 MB` or `±0 B`.
fn signed(before: u64, after: u64) -> String {
    let sign = match after.cmp(&before) {
        std::cmp::Ordering::Greater => "+",
        std::cmp::Ordering::Less => "−",
        std::cmp::Ordering::Equal => "±",
    };
    format!("{sign}{}", format_bytes(after.abs_diff(before)))
}
