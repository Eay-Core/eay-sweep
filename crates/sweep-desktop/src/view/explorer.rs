//! Lightweight Storage Explorer: breadcrumb drill-down, instant index search,
//! visual size share bars, and a right-hand Inspector with storage hygiene actions.

use super::icons;
use super::kit;
use super::{fmt_count, parent_hint, plural, progress, root_label};
use crate::worker::IndexState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Breadcrumb, BreadcrumbItem, Button, ButtonVariant, ControlSize,
    DescriptionItem, DescriptionList, Icon, IconKind, TextInput, ToggleGroup, ToggleGroupItem,
    VirtualList, ui,
};
use eayui_core::{DragOut, EayTheme, FontWeight, NodeId, UiArena};
use std::path::Path;
use sweep_domain::entities::file_index::{ExplorerSort, IndexEntry};
use sweep_domain::value_objects::byte_size::format_bytes;

const ROW_H: f32 = 46.0;
const SCROLL_EXPLORER: u64 = 14;
const INSPECTOR_W: f32 = 300.0;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let target = app.explorer_root();
    let index_state = app.worker.index_state(target);
    let covering = app.worker.index_covering(&app.explorer_dir);

    let Some(idx) = covering else {
        let intro = format!(
            "Lists every file in {} so you can browse folders, see their full sizes and search with {}+K.",
            root_label(target),
            if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            }
        );
        return match index_state {
            IndexState::Running { started, entries } => {
                let p = progress(
                    arena,
                    t,
                    "Indexing files & folders".into(),
                    entries,
                    started,
                );
                let cancel = ui!(arena, t =>
                    Button("Cancel", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_INDEX_CANCEL))
                );
                kit::panel(arena, t, "Building file index", &intro, Some(cancel), p)
            }
            IndexState::Failed(e) => {
                let retry = ui!(arena, t =>
                    Button("Try again", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_INDEX_REFRESH))
                );
                kit::empty(
                    arena,
                    t,
                    IconKind::AlertTriangle,
                    "Indexing failed",
                    &e,
                    vec![retry],
                )
            }
            _ => {
                let go = ui!(arena, t =>
                    Button("Index folder", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_INDEX_REFRESH))
                );
                kit::empty(
                    arena,
                    t,
                    IconKind::FolderOpen,
                    "Ready to explore",
                    &intro,
                    vec![go],
                )
            }
        };
    };

    let crumbs_vec: Vec<&Path> = app.explorer_dir.ancestors().collect();
    let crumb_items: Vec<BreadcrumbItem> = crumbs_vec
        .iter()
        .rev()
        .enumerate()
        .map(|(i, p)| {
            let label = root_label(p);
            let is_last = i + 1 == crumbs_vec.len();
            if is_last {
                BreadcrumbItem::current(label)
            } else {
                BreadcrumbItem::link(label, msg(ACT_EXPLORER_CRUMB_BASE + i as u64))
            }
        })
        .collect();
    let breadcrumb = Breadcrumb::new(crumb_items).one_line().build(arena, t);

    let sort_toggle = ToggleGroup::new(ExplorerSort::ALL.iter().enumerate().map(|(i, s)| {
        ToggleGroupItem::new(
            s.label(),
            app.explorer_sort == *s,
            msg(ACT_EXPLORER_SORT_BASE + i as u64),
        )
    }))
    .size(ControlSize::Sm)
    .build(arena, t);

    let is_reindexing = matches!(index_state, IndexState::Running { .. });
    let search_input = TextInput::new(app.explorer_query.as_str())
        .placeholder("Search indexed tree (ext:dmg, >100mb, is:dir)…")
        .field_id(FIELD_EXPLORER_SEARCH)
        .size(ControlSize::Sm)
        .build(arena, t);
    let top_bar = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Button("Up", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::ArrowUp, disabled: app.explorer_dir.parent().is_none(), on_click: msg(ACT_EXPLORER_UP)),
                Container(grow: 1.0, min_w: 180.0, child: breadcrumb),
                Button(
                    if is_reindexing { "Indexing…" } else { "Re-index" },
                    variant: ButtonVariant::Outline,
                    size: ControlSize::Sm,
                    leading_icon: IconKind::RefreshCw,
                    disabled: is_reindexing,
                    on_click: msg(ACT_INDEX_REFRESH),
                ),
            ]),
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Icon(IconKind::Search, size: 15.0, color: c.text_muted),
                Container(grow: 1.0, min_w: 220.0, child: search_input),
                if !app.explorer_query.is_empty() {
                    Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_EXPLORER_CLEAR_QUERY))
                }
                sort_toggle,
            ]),
        ])
    );

    let entries = app.explorer_entries();
    let total_bytes: u64 = if app.explorer_query.trim().is_empty() {
        entries.iter().map(|e| e.size).sum::<u64>().max(1)
    } else {
        idx.total_size().max(1)
    };
    let max_entry = entries.iter().map(|e| e.size).max().unwrap_or(1).max(1);
    let selected_path = app.explorer_selected.clone();
    let is_searching = !app.explorer_query.trim().is_empty();
    let root = app.root.clone();

    let list_panel = if entries.is_empty() {
        let msg = if is_searching {
            "No indexed files or folders matched your query."
        } else {
            "This folder has no indexed items."
        };
        kit::empty(arena, t, IconKind::Folder, "Nothing here", msg, Vec::new())
    } else {
        let list_h = (arena.viewport_height - 340.0).max(320.0);
        let vlist = ui!(arena, t =>
            VirtualList(entries.len(), ROW_H, list_h, SCROLL_EXPLORER, |a: &mut UiArena, t: &EayTheme, i: usize| {
                let e = &entries[i];
                let selected = selected_path.as_ref() == Some(&e.path);
                let (icon, tint) = if e.is_dir {
                    (IconKind::Folder, Some(t.colors.accent))
                } else {
                    icons::file_icon(&e.path)
                };
                let pct = share(e.size, total_bytes);
                let bar_frac = (e.size as f32 / max_entry as f32).clamp(0.02, 1.0);
                let bar_w = (bar_frac * 90.0).round();
                let date = chrono::DateTime::from_timestamp(e.modified_unix, 0)
                    .map_or_else(|| "—".into(), |d| d.format("%Y-%m-%d").to_string());
                let sub = if is_searching {
                    parent_hint(&e.path, &root)
                } else if e.is_dir {
                    format!("{} · modified {date}", plural(e.child_count as u64, "item"))
                } else {
                    format!("{} · modified {date}", e.kind_label())
                };
                let row_bg = if selected {
                    t.colors.elevated
                } else {
                    t.colors.surface
                };
                let row = ui!(a, t =>
                    Container(
                        h: ROW_H,
                        w_full,
                        px: t.space.sm,
                        rounded: t.radius.md,
                        bg: row_bg,
                        on_click: msg(ACT_EXPLORER_ROW_BASE + i as u64),
                        child: Row(h: ROW_H, w_full, gap: t.space.sm, items_center, children: [
                            Icon(icon, size: 16.0, color: tint.unwrap_or(t.colors.text_muted)),
                            Column(grow: 1.0, min_w: 0.0, gap: 1.0, children: [
                                Text(e.name.clone(), size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }, cut: Middle),
                                Text(sub, size: t.type_scale.caption, color: t.colors.text_muted, max_lines: 1),
                            ]),
                            Container(w: 96.0, h: 6.0, rounded: 3.0, bg: t.colors.elevated, clip, child:
                                Row(w_full, h: 6.0, children: [
                                    Container(w: bar_w, h: 6.0, rounded: 3.0, bg: if e.is_dir { t.colors.accent } else { t.colors.info }),
                                ])
                            ),
                            Column(w: 78.0, gap: 1.0, items_end, children: [
                                Text(format_bytes(e.size), size: t.type_scale.caption, weight: SemiBold),
                                Text(pct, size: t.type_scale.caption, color: t.colors.text_muted),
                            ]),
                            // Files keep the room of the button, so the columns line up.
                            Row(w: 36.0, justify_center, children: [
                            if e.is_dir {
                                Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::ChevronRight, on_click: msg(ACT_EXPLORER_DRILL_BASE + i as u64))
                            }
                            ]),
                        ])
                    )
                );
                a.drag_out(row, msg(ACT_DRAGGED_OUT), DragOut::files([&e.path]));
                row
            }, overscan: 3, shrink_to_fit)
        );
        let subtitle = if is_searching {
            format!("{} matches across index (largest first)", entries.len())
        } else {
            format!(
                "{} in {} · {}",
                plural(entries.len() as u64, "item"),
                root_label(&app.explorer_dir),
                format_bytes(total_bytes)
            )
        };
        let listed = indexed_ago(idx.built_unix());
        let note = if idx.truncated() {
            format!(
                "{listed} · only the first {} items are listed; folder sizes include everything",
                fmt_count(idx.len() as u64)
            )
        } else {
            format!("{listed} · Enter or › opens · drag a row out to copy it")
        };
        kit::panel(arena, t, &subtitle, &note, None, vlist)
    };

    let selected_entry = app.explorer_selected_entry();
    let inspector = inspector_panel(arena, t, selected_entry.as_ref(), total_bytes);

    let split = ui!(arena, t =>
        Row(w_full, gap: t.space.md, items_start, wrap, children: [
            Container(grow: 1.0, min_w: 360.0, child: list_panel),
            Container(w: INSPECTOR_W, min_w: 260.0, child: inspector),
        ])
    );

    ui!(arena, t => Column(w_full, gap: t.space.md, children: [top_bar, split]))
}

/// `Listed 5 min ago`: how old the index is.
fn indexed_ago(built_unix: i64) -> String {
    let secs = (chrono::Utc::now().timestamp() - built_unix).max(0);
    match secs {
        0..60 => "Listed just now".into(),
        60..3600 => format!("Listed {} min ago", secs / 60),
        3600..86_400 => format!("Listed {} h ago", secs / 3600),
        _ => format!("Listed {} ago", plural(secs as u64 / 86_400, "day")),
    }
}

/// `12.3%`, or `<0.1%` for something small that is there.
fn share(size: u64, total: u64) -> String {
    let pct = size as f64 / total.max(1) as f64 * 100.0;
    if size > 0 && pct < 0.1 {
        "<0.1%".into()
    } else {
        format!("{pct:.1}%")
    }
}

fn inspector_panel(
    arena: &mut UiArena,
    t: &EayTheme,
    entry: Option<&IndexEntry>,
    parent_total: u64,
) -> NodeId {
    let c = &t.colors;
    let Some(e) = entry else {
        let body = ui!(arena, t =>
            Column(w_full, gap: t.space.xs, children: [
                Text("Select any file or folder on the left to inspect its size, path, and quick actions.", size: t.type_scale.small, color: c.text_muted),
            ])
        );
        return kit::panel(arena, t, "Inspector", "No item selected", None, body);
    };

    let (icon, tint) = if e.is_dir {
        (IconKind::Folder, Some(c.accent))
    } else {
        icons::file_icon(&e.path)
    };
    let date = chrono::DateTime::from_timestamp(e.modified_unix, 0).map_or_else(
        || "Unknown".into(),
        |d| d.format("%Y-%m-%d %H:%M").to_string(),
    );
    let path_str = e.path.display().to_string();

    let mut items = vec![
        DescriptionItem::new("Size on disk", format_bytes(e.size)),
        DescriptionItem::new("Share", share(e.size, parent_total)),
        DescriptionItem::new("Modified", date),
    ];
    if e.is_dir {
        let n = fmt_count(e.child_count as u64);
        items.push(DescriptionItem::new("Direct items", n));
    }
    let details = DescriptionList::new(items)
        .columns(1)
        .labels_beside(true)
        .compact(true)
        .build(arena, t);

    let primary_open = if e.is_dir {
        ui!(arena, t =>
            Button("Open folder", variant: ButtonVariant::Primary, size: ControlSize::Sm, leading_icon: IconKind::FolderOpen, on_click: msg(ACT_EXPLORER_OPEN_DIR))
        )
    } else {
        ui!(arena, t =>
            Button("Open", variant: ButtonVariant::Primary, size: ControlSize::Sm, leading_icon: IconKind::ExternalLink, on_click: msg(ACT_EXPLORER_OPEN_FILE))
        )
    };

    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Row(w_full, gap: t.space.sm, items_center, children: [
                Icon(icon, size: 22.0, color: tint.unwrap_or(c.text_muted)),
                Column(grow: 1.0, min_w: 0.0, gap: 2.0, children: [
                    Text(e.name.clone(), size: t.type_scale.body, weight: SemiBold, max_lines: 2),
                    Badge(e.kind_label(), tone: if e.is_dir { BadgeTone::Info } else { BadgeTone::Neutral }),
                ]),
            ]),
            Container(w_full, p: t.space.xs, rounded: t.radius.sm, bg: c.elevated, child:
                Text(path_str, size: t.type_scale.caption, color: c.text_muted, max_lines: 3, cut: Middle)
            ),
            details,
            Column(w_full, gap: t.space.xs, children: [
                primary_open,
                Button(
                    if cfg!(target_os = "macos") {
                        "Reveal in Finder"
                    } else if cfg!(windows) {
                        "Show in Explorer"
                    } else {
                        "Show in Files"
                    },
                    variant: ButtonVariant::Outline,
                    size: ControlSize::Sm,
                    leading_icon: IconKind::ExternalLink,
                    on_click: msg(ACT_EXPLORER_REVEAL),
                ),
                Row(w_full, gap: t.space.xs, children: [
                    Container(grow: 1.0, basis: 0.0, child: Button("Copy", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::Copy, on_click: msg(ACT_EXPLORER_COPY_FILE))),
                    Container(grow: 1.0, basis: 0.0, child: Button("Copy path", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_EXPLORER_COPY_PATH))),
                ]),
                Button("Scan from here", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::Search, on_click: msg(ACT_EXPLORER_SCAN_HERE)),
                Button("Backup to cloud", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::CloudUpload, on_click: msg(ACT_EXPLORER_BACKUP)),
                Button("Offload (free space)", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::Archive, on_click: msg(ACT_EXPLORER_OFFLOAD)),
                if e.is_dir {
                    Button("Exclude folder", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::EyeOff, on_click: msg(ACT_EXPLORER_EXCLUDE))
                }
                Button("Move to Trash", variant: ButtonVariant::Danger, size: ControlSize::Sm, leading_icon: IconKind::Trash2, on_click: msg(ACT_EXPLORER_TRASH_OPEN)),
            ]),
        ])
    );

    kit::panel(
        arena,
        t,
        "Inspector",
        if e.is_dir {
            "Folder details"
        } else {
            "File details"
        },
        None,
        body,
    )
}
