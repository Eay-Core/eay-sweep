use super::icons;
use super::kit;
use super::{plural, rel, selection};
use crate::*;
use eayui_components::{
    Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, Icon, IconKind, Item, ItemActions,
    ItemContent, ItemFooter, ItemGroup, ItemMedia, ItemSize, ItemVariant, VirtualList, ui,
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
    let mut groups: Vec<Group> = JunkKind::ALL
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
    groups.sort_by_key(|g| std::cmp::Reverse(g.bytes));
    if groups.is_empty() {
        return kit::empty(
            arena,
            t,
            IconKind::Sparkles,
            "No junk here",
            "No build output or dependency folders were found in this folder.",
            Vec::new(),
        );
    }
    let (n_sel, sel_bytes) = selection(app, r);
    // The worker ignores a clean while this folder is still being (re)scanned.
    let busy = app.worker.running().contains(&app.root);
    let total: u64 = groups.iter().map(|g| g.bytes).sum();

    let actions = ui!(arena, t =>
        Row(gap: t.space.xs, items_center, children: [
            Button("Select all", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_SELECT_ALL)),
            Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: n_sel == 0, on_click: msg(ACT_SELECT_NONE)),
            Button(
                if n_sel == 0 { "Move to Trash".to_string() } else { format!("Move {n_sel} to Trash · {}", format_bytes(sel_bytes)) },
                variant: ButtonVariant::Danger,
                size: ControlSize::Sm,
                disabled: n_sel == 0 || busy,
                on_click: msg(ACT_TRASH_OPEN),
            ),
        ])
    );
    let rows: Vec<NodeId> = groups.iter().map(|g| group(app, r, g, arena, t)).collect();
    let list = ItemGroup::new(rows).gap(t.space.sm).build(arena, t);
    kit::panel(
        arena,
        t,
        &format!("{} reclaimable", format_bytes(total)),
        &format!(
            "{} in {} kinds. Your tools recreate them on the next build or install.",
            plural(r.junk.len() as u64, "folder"),
            groups.len()
        ),
        Some(actions),
        list,
    )
}

/// One kind: tri-state checkbox, name and size, and the folder list when expanded.
fn group(app: &SweepApp, r: &ScanReport, g: &Group, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let expanded = app.expanded.contains(&g.kind);
    let state = if g.selected == 0 {
        CheckboxState::Unchecked
    } else if g.selected == g.items.len() {
        CheckboxState::Checked
    } else {
        CheckboxState::Indeterminate
    };
    let check = ui!(arena, t =>
        Checkbox(state, anim_id: 1_000_000 + g.k as u64, on_click: msg(ACT_GROUP_TOGGLE_BASE + g.k as u64))
    );
    let media = ItemMedia::new(check).build(arena, t);
    let desc = format!(
        "{} · {}{}",
        plural(g.items.len() as u64, "folder"),
        format_bytes(g.bytes),
        if g.selected > 0 && g.selected < g.items.len() {
            format!(" · {} selected", g.selected)
        } else {
            String::new()
        }
    );
    let (kind_icon, kind_color) = icons::junk_icon(g.kind);
    let lines = ui!(arena, t =>
        Column(w_full, gap: 2.0, children: [
            Row(gap: 6.0, items_center, children: [
                Icon(kind_icon, size: 15.0, color: kind_color),
                Text(g.kind.label(), size: t.type_scale.small, weight: SemiBold, no_wrap: true),
            ]),
            Text(desc, size: t.type_scale.caption, color: c.text_muted, no_wrap: true),
        ])
    );
    let content = ItemContent::new([lines]).build(arena);
    let toggle = ui!(arena, t =>
        Button(
            if expanded { "Hide" } else { "Show folders" },
            variant: ButtonVariant::Ghost,
            size: ControlSize::Sm,
            on_click: msg(ACT_GROUP_EXPAND_BASE + g.k as u64),
        )
    );
    let mut item = Item::new()
        .variant(ItemVariant::Outline)
        .size(ItemSize::Sm)
        .media(media)
        .content(content)
        .actions(ItemActions::new([toggle]).build(arena));
    if expanded {
        let list_h = (g.items.len() as f32 * (ROW_H + ROW_GAP)).min(LIST_MAX_H);
        // Only visible rows are built: one group can hold thousands of folders.
        let list = ui!(arena, t =>
            VirtualList(g.items.len(), ROW_H, list_h, SCROLL_GROUP_BASE + g.k as u64, |a: &mut UiArena, t: &EayTheme, i: usize| {
                let idx = g.items[i];
                let j = &r.junk[idx];
                ui!(a, t =>
                    Container(h: ROW_H, w_full, child: Checkbox(
                        if app.selected.contains(&j.path) { CheckboxState::Checked } else { CheckboxState::Unchecked },
                        label: rel(r, &j.path),
                        description: format_bytes(j.bytes),
                        anim_id: idx as u64,
                        on_click: msg(ACT_JUNK_BASE + idx as u64),
                    ))
                )
            }, row_gap: ROW_GAP)
        );
        item = item.footer(ItemFooter::new(list).build(arena));
    }
    item.build(arena, t)
}
