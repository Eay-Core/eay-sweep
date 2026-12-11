use super::{card, plural, rel, selection};
use crate::*;
use eayui_components::{
    Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, VirtualList, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::junk::JunkKind;
use sweep_domain::value_objects::byte_size::format_bytes;

const ROW_H: f32 = 44.0;
const ROW_GAP: f32 = 4.0;
const LIST_MAX_H: f32 = 280.0;
const SCROLL_GROUP_BASE: u64 = 10;

/// Junk of one kind: indices into `report.junk`, total bytes and how many are selected.
struct Group {
    k: usize,
    kind: JunkKind,
    items: Vec<usize>,
    bytes: u64,
    selected: usize,
}

/// Junk grouped by kind: one checkbox per group, expandable to the individual folders.
pub fn view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let groups: Vec<Group> = JunkKind::ALL
        .iter()
        .enumerate()
        .map(|(k, &kind)| {
            let items: Vec<usize> = (0..r.junk.len())
                .filter(|&i| r.junk[i].kind == kind)
                .collect();
            Group {
                k,
                kind,
                bytes: items.iter().map(|&i| r.junk[i].bytes).sum(),
                selected: items
                    .iter()
                    .filter(|&&i| app.selected.contains(&r.junk[i].path))
                    .count(),
                items,
            }
        })
        .filter(|g| !g.items.is_empty())
        .collect();
    let (n_sel, sel_bytes) = selection(app, r);
    // The worker ignores a clean while this folder is still being (re)scanned.
    let busy = app.worker.running().contains(&app.root);

    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Row(w_full, items_center, justify_between, gap: t.space.sm, wrap, children: [
                Text(
                    "Build output and dependency folders. Your tools recreate them on the next build or install.",
                    color: c.text_muted,
                    size: t.type_scale.small,
                ),
                Row(gap: t.space.sm, items_center, children: [
                    Button("Select all", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: ACT_SELECT_ALL),
                    Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: n_sel == 0, on_click: ACT_SELECT_NONE),
                    Button(
                        if n_sel == 0 { "Move to Trash".to_string() } else { format!("Move {n_sel} to Trash · {}", format_bytes(sel_bytes)) },
                        variant: ButtonVariant::Danger,
                        size: ControlSize::Sm,
                        disabled: n_sel == 0 || busy,
                        on_click: ACT_TRASH_OPEN,
                    ),
                ]),
            ]),
            if groups.is_empty() {
                Text("No junk folders found here.", color: c.text_muted)
            }
            for g in &groups {
                let expanded = app.expanded.contains(&g.kind);
                let state = if g.selected == 0 {
                    CheckboxState::Unchecked
                } else if g.selected == g.items.len() {
                    CheckboxState::Checked
                } else {
                    CheckboxState::Indeterminate
                };
                let list_h = (g.items.len() as f32 * (ROW_H + ROW_GAP)).min(LIST_MAX_H);
                Column(w_full, gap: t.space.sm, p: t.space.md, bg: c.elevated, border: (1.0, c.border), rounded: t.radius.md, children: [
                    Row(w_full, items_center, justify_between, children: [
                        Checkbox(
                            state,
                            label: g.kind.label(),
                            description: format!("{} · {}", plural(g.items.len() as u64, "folder"), format_bytes(g.bytes)),
                            anim_id: 1_000_000 + g.k as u64,
                            on_click: ACT_GROUP_TOGGLE_BASE + g.k as u64,
                        ),
                        Button(
                            if expanded { "Hide" } else { "Show folders" },
                            variant: ButtonVariant::Ghost,
                            size: ControlSize::Sm,
                            on_click: ACT_GROUP_EXPAND_BASE + g.k as u64,
                        ),
                    ]),
                    if expanded {
                        // Only visible rows are built: one group can hold thousands of folders.
                        VirtualList(g.items.len(), ROW_H, list_h, SCROLL_GROUP_BASE + g.k as u64, |a: &mut UiArena, t: &EayTheme, i: usize| {
                            let idx = g.items[i];
                            let j = &r.junk[idx];
                            ui!(a, t =>
                                Container(h: ROW_H, w_full, child: Checkbox(
                                    if app.selected.contains(&j.path) { CheckboxState::Checked } else { CheckboxState::Unchecked },
                                    label: rel(r, &j.path),
                                    description: format_bytes(j.bytes),
                                    anim_id: idx as u64,
                                    on_click: ACT_JUNK_BASE + idx as u64,
                                ))
                            )
                        }, row_gap: ROW_GAP)
                    }
                ])
            }
        ])
    );
    card(arena, t, "Junk", body)
}
