//! Clutter Sweep: screenshots, empty folders, zero-byte files (preserving marker files), and broken symlinks.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::ClutterState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, ChipItem, Chips, ControlSize, IconKind, ItemGroup, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::clutter::ClutterKind;
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let folder = super::root_label(&app.root);

    let mut chip_items = vec![
        ChipItem::new("All", app.clutter_filter.is_none()).on_click(msg(ACT_CLUTTER_KIND_BASE)),
    ];
    for (i, kind) in ClutterKind::ALL.iter().enumerate() {
        chip_items.push(
            ChipItem::new(kind.label(), app.clutter_filter == Some(*kind))
                .on_click(msg(ACT_CLUTTER_KIND_BASE + 1 + i as u64)),
        );
    }
    let chips = Chips::new(chip_items).build(arena, t);
    let scan_btn = Button::new("Scan clutter")
        .variant(ButtonVariant::Outline)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::RefreshCw)
        .on_click(msg(ACT_CLUTTER_SCAN))
        .build(arena, t);
    let toolbar = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, items_center, children: [
            chips,
            scan_btn,
        ])
    );

    match app.worker.clutter_state() {
        ClutterState::Idle => {
            let start = ui!(arena, t =>
                Button(format!("Scan clutter in {folder}"), variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_CLUTTER_SCAN))
            );
            kit::empty(
                arena,
                t,
                IconKind::Sparkles,
                "Sweep harmless clutter",
                "Finds screenshots, empty folders, zero-byte files (skipping .gitkeep, .keep, __init__.py, .env, .nomedia), and broken symlinks. Everything moves to Trash.",
                vec![start],
            )
        }
        ClutterState::Running { started } => progress(
            arena,
            t,
            format!("Scanning clutter under {}", app.root.display()),
            0,
            started,
        ),
        ClutterState::Ready(items) => {
            let filtered: Vec<_> = items
                .iter()
                .enumerate()
                .filter(|(_, item)| app.clutter_filter.is_none_or(|k| k == item.kind))
                .collect();

            if filtered.is_empty() {
                return ui!(arena, t =>
                    Column(w_full, gap: t.space.md, children: [
                        toolbar,
                        kit::empty(
                            arena,
                            t,
                            IconKind::Check,
                            "No clutter found",
                            "This folder looks tidy for the selected filter.",
                            Vec::new(),
                        ),
                    ])
                );
            }

            let sel_items = app.selected_clutter_items();
            let sel_bytes: u64 = sel_items.iter().map(|i| i.bytes).sum();
            let action_bar = ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                    Text(
                        format!("{} found", plural(filtered.len() as u64, "item")),
                        size: t.type_scale.small,
                        color: c.text_muted,
                    ),
                    Button("Select all", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_CLUTTER_SELECT_ALL)),
                    Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: sel_items.is_empty(), on_click: msg(ACT_CLUTTER_CLEAR)),
                    if !sel_items.is_empty() {
                        Button(
                            format!("Move {} to Trash ({})", plural(sel_items.len() as u64, "item"), format_bytes(sel_bytes)),
                            variant: ButtonVariant::Primary,
                            size: ControlSize::Sm,
                            on_click: msg(ACT_CLUTTER_TRASH_OPEN),
                        )
                    }
                ])
            );

            let rows: Vec<NodeId> = filtered
                .iter()
                .map(|(orig_idx, item)| {
                    let selected = app.clutter_selected.contains(&item.path);
                    let rel_path = item
                        .path
                        .strip_prefix(&app.root)
                        .unwrap_or(&item.path)
                        .display()
                        .to_string();
                    let (icon, tint) = match item.kind {
                        ClutterKind::Screenshot | ClutterKind::ZeroByteFile => {
                            icons::file_icon(&item.path)
                        }
                        ClutterKind::EmptyFolder => (IconKind::FolderX, None),
                        ClutterKind::BrokenSymlink => (IconKind::OctagonAlert, None),
                    };
                    let tone = match item.kind {
                        ClutterKind::Screenshot => BadgeTone::Info,
                        ClutterKind::BrokenSymlink => BadgeTone::Warning,
                        _ => BadgeTone::Neutral,
                    };
                    let badge = ui!(arena, t => Badge(item.kind.label(), tone: tone));
                    let reveal_btn = Button::new("Reveal")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .leading_icon(IconKind::ExternalLink)
                        .on_click(msg(ACT_REVEAL_CLUTTER_BASE + *orig_idx as u64))
                        .build(arena, t);
                    let sel_btn = ui!(arena, t =>
                        Button(
                            if selected { "Selected" } else { "Select" },
                            variant: if selected { ButtonVariant::Primary } else { ButtonVariant::Outline },
                            size: ControlSize::Sm,
                            on_click: msg(ACT_CLUTTER_ITEM_BASE + *orig_idx as u64),
                        )
                    );
                    let mut trailing = vec![badge];
                    if item.size_bytes > 0 {
                        trailing.push(kit::amount(arena, t, format_bytes(item.size_bytes)));
                    }
                    trailing.push(reveal_btn);
                    trailing.push(sel_btn);
                    let mut row = ListRow::new(icon, &rel_path, &item.detail);
                    row.tint = tint;
                    row.mono = true;
                    row.outline = selected;
                    row.trailing = trailing;
                    row.build(arena, t)
                })
                .collect();

            let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
            let panel = kit::panel(
                arena,
                t,
                "Detected clutter",
                "Skipped .git, node_modules, target, Library, venv, DerivedData, and marker files (.gitkeep, .keep, __init__.py, .env, .nomedia).",
                None,
                list,
            );

            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    toolbar,
                    action_bar,
                    panel,
                ])
            )
        }
    }
}
