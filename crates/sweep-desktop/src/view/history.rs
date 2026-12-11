use super::{card, plural, root_label};
use crate::*;
use eayui_components::{Badge, BadgeTone, Button, ButtonVariant, ControlSize, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::history::CleanupRecord;
use sweep_domain::value_objects::byte_size::format_bytes;

const SAMPLE: usize = 3;

/// Every cleanup, newest first, each with Undo while its items are still in the Trash.
pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let records = app.worker.history();
    let running = app.worker.running();
    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Text(
                "Undo moves items back from the Trash to where they were. It stops working for items \
                 removed from the Trash or once the Trash is emptied; nothing is ever overwritten.",
                color: c.text_muted,
                size: t.type_scale.small,
            ),
            if records.is_empty() {
                Text("No cleanups yet.", color: c.text_muted)
            }
            for (i, r) in records.iter().enumerate().rev() {
                let busy = running.contains(&r.root);
                Row(w_full, items_center, gap: t.space.md, p: t.space.md, bg: c.elevated, border: (1.0, c.border), rounded: t.radius.md, children: [
                    Column(grow: 1.0, min_w: 0.0, gap: 2.0, children: [
                        Text(
                            format!("Moved {} to Trash · {}", plural(r.items.len() as u64, &r.noun), format_bytes(r.bytes())),
                            size: t.type_scale.small,
                            weight: SemiBold,
                        ),
                        Text(format!("{} · in {}", when(r.at_unix), root_label(&r.root)), size: t.type_scale.caption, color: c.text_muted),
                        Text(sample(r), size: t.type_scale.caption, color: c.text_muted, family: Mono, no_wrap: true),
                    ]),
                    if r.fully_restored() {
                        Badge("Restored", tone: BadgeTone::Success)
                    } else {
                        Button(
                            if busy { "Working…" } else { "Undo" },
                            variant: ButtonVariant::Outline,
                            size: ControlSize::Sm,
                            disabled: busy || r.restorable() == 0,
                            on_click: ACT_UNDO_BASE + i as u64,
                        )
                    }
                ])
            }
        ])
    );
    card(arena, t, "Cleanups", body)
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
