use super::kit::{self, ListRow};
use super::{plural, root_label};
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, ControlSize, IconKind, ItemGroup, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::history::CleanupRecord;
use sweep_domain::value_objects::byte_size::format_bytes;

const SAMPLE: usize = 3;

/// Every cleanup, newest first, each with Undo while its items are still in the Trash.
pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let records = app.worker.history();
    if records.is_empty() {
        return kit::empty(
            arena,
            t,
            IconKind::Clock,
            "No cleanups yet",
            "Everything you move to the Trash from Junk or Duplicates shows up here, ready to undo.",
            Vec::new(),
        );
    }
    let running = app.worker.running();
    let mut rows = Vec::new();
    for (i, r) in records.iter().enumerate().rev() {
        let busy = running.contains(&r.root);
        let action = if r.fully_restored() {
            ui!(arena, t => Badge("Restored", tone: BadgeTone::Success))
        } else {
            ui!(arena, t =>
                Button(
                    if busy { "Working…" } else { "Undo" },
                    variant: ButtonVariant::Outline,
                    size: ControlSize::Sm,
                    disabled: busy || r.restorable() == 0,
                    on_click: msg(ACT_UNDO_BASE + i as u64),
                )
            )
        };
        let title = if r.has_moves() {
            format!("Reorganized {}", plural(r.items.len() as u64, &r.noun))
        } else {
            format!(
                "Moved {} to Trash · {}",
                plural(r.items.len() as u64, &r.noun),
                format_bytes(r.bytes())
            )
        };
        let detail = format!(
            "{} · in {} · {}",
            when(r.at_unix),
            root_label(&r.root),
            sample(r)
        );
        let mut row = ListRow::new(
            if r.fully_restored() {
                IconKind::Check
            } else {
                IconKind::Clock
            },
            &title,
            &detail,
        );
        row.tint = r.fully_restored().then_some(c.success);
        row.trailing = vec![action];
        row.outline = true;
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(t.space.sm).build(arena, t);
    kit::panel(
        arena,
        t,
        "Cleanups",
        "Undo moves trashed items and AI Organize moves/renames back where they were. Nothing is ever overwritten.",
        None,
        list,
    )
}

/// `2024-03-01 14:05` in local time.
fn when(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0).map_or_else(String::new, |d| {
        d.with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    })
}

/// First few item names, `+N more`, restored ones marked.
fn sample(r: &CleanupRecord) -> String {
    let mut names: Vec<String> = r
        .items
        .iter()
        .take(SAMPLE)
        .map(|i| {
            let rel = i.original.strip_prefix(&r.root).unwrap_or(&i.original);
            let mark = if i.restored { " ✓" } else { "" };
            format!("{}{mark}", rel.display())
        })
        .collect();
    if r.items.len() > SAMPLE {
        names.push(format!("+{} more", r.items.len() - SAMPLE));
    }
    names.join(", ")
}
