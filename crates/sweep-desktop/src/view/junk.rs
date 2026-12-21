use super::icons;
use super::kit;
use super::{plural, rel, selection};
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, Icon, IconKind,
    Item, ItemActions, ItemContent, ItemFooter, ItemGroup, ItemMedia, ItemSize, ItemVariant,
    VirtualList, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::services::junk::JunkKind;
use sweep_domain::value_objects::byte_size::format_bytes;

const ROW_H: f32 = 46.0;
const ROW_GAP: f32 = 4.0;
const LIST_MAX_H: f32 = 300.0;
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
            variant: if expanded { ButtonVariant::Outline } else { ButtonVariant::Ghost },
            size: ControlSize::Sm,
            leading_icon: if expanded { IconKind::ChevronDown } else { IconKind::ChevronRight },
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
                let checked = app.selected.contains(&j.path);
                let rel_path = rel(r, &j.path);
                let name = j
                    .path
                    .file_name()
                    .map_or_else(|| rel_path.clone(), |n| n.to_string_lossy().into_owned());
                let parent = j
                    .path
                    .parent()
                    .map(|p| rel(r, p))
                    .filter(|p| !p.is_empty())
                    .unwrap_or_else(|| "this folder".into());
                let row_bg = if checked { t.colors.elevated } else { t.colors.surface };
                ui!(a, t =>
                    Container(
                        h: ROW_H,
                        w_full,
                        px: t.space.sm,
                        rounded: t.radius.md,
                        bg: row_bg,
                        border: (1.0, t.colors.border),
                        child: Row(h: ROW_H, w_full, gap: t.space.sm, items_center, children: [
                            Checkbox(
                                if checked { CheckboxState::Checked } else { CheckboxState::Unchecked },
                                anim_id: idx as u64,
                                on_click: msg(ACT_JUNK_BASE + idx as u64),
                            ),
                            Icon(IconKind::Folder, size: 15.0, color: kind_color),
                            Column(grow: 1.0, min_w: 0.0, gap: 1.0, children: [
                                Text(name, size: t.type_scale.small, weight: Medium, no_wrap: true),
                                Text(parent, size: t.type_scale.caption, color: t.colors.text_muted, no_wrap: true),
                            ]),
                            Badge(format_bytes(j.bytes), tone: BadgeTone::Neutral),
                            Button(
                                "",
                                variant: ButtonVariant::Ghost,
                                size: ControlSize::Sm,
                                leading_icon: IconKind::ExternalLink,
                                on_click: msg(ACT_REVEAL_JUNK_BASE + idx as u64),
                            ),
                        ])
                    )
                )
            }, row_gap: ROW_GAP)
        );
        let drawer = ui!(arena, t =>
            Column(w_full, gap: t.space.xs, children: [
                Container(w_full, h: 1.0, bg: c.border),
                Container(
                    w_full,
                    p: t.space.xs,
                    rounded: t.radius.md,
                    bg: c.canvas,
                    border: (1.0, c.border),
                    child: list,
                ),
            ])
        );
        item = item.footer(ItemFooter::new(drawer).build(arena));
    }
    item.build(arena, t)
}
