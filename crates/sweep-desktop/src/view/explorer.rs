//! Lightweight Storage Explorer: breadcrumb drill-down, instant index search,
//! visual size share bars, and a right-hand Inspector with storage hygiene actions.

use super::icons;
use super::kit;
use super::{plural, progress, root_label};
use crate::worker::IndexState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Breadcrumb, BreadcrumbItem, Button, ButtonVariant, ControlSize, Icon,
    IconKind, TextInput, ToggleGroup, ToggleGroupItem, VirtualList, ui,
};
use eayui_core::{EayTheme, FontWeight, NodeId, UiArena};
use std::path::Path;
use sweep_domain::entities::file_index::{ExplorerSort, IndexEntry};
use sweep_domain::value_objects::byte_size::format_bytes;

const ROW_H: f32 = 46.0;
const SCROLL_EXPLORER: u64 = 14;
const INSPECTOR_W: f32 = 300.0;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let index_state = app.worker.index_state(&app.root);
    let covering = app
        .worker
        .index_covering(&app.explorer_dir)
        .or_else(|| app.worker.index_covering(&app.root));

    let Some(idx) = covering else {
        let intro = format!(
            "Build a fast in-memory index of {} to browse folders, see recursive sizes, and search globally with Cmd+K.",
            root_label(&app.root)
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
    let breadcrumb = Breadcrumb::new(crumb_items).build(arena, t);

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
        idx.root_size.max(1)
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
        let list_h = (entries.len() as f32 * ROW_H).min((arena.viewport_height - 340.0).max(320.0));
        let vlist = ui!(arena, t =>
            VirtualList(entries.len(), ROW_H, list_h, SCROLL_EXPLORER, |a: &mut UiArena, t: &EayTheme, i: usize| {
                let e = &entries[i];
                let selected = selected_path.as_ref() == Some(&e.path);
                let (icon, tint) = if e.is_dir {
                    (IconKind::Folder, Some(t.colors.accent))
                } else {
                    icons::file_icon(&e.path)
                };
                let pct = e.size as f32 / total_bytes as f32 * 100.0;
                let bar_frac = (e.size as f32 / max_entry as f32).clamp(0.02, 1.0);
                let bar_w = (bar_frac * 90.0).round();
                let date = chrono::DateTime::from_timestamp(e.modified_unix, 0)
                    .map_or_else(|| "—".into(), |d| d.format("%Y-%m-%d").to_string());
                let sub = if is_searching {
                    e.parent
                        .strip_prefix(&root)
                        .ok()
                        .map(|p| p.display().to_string())
                        .filter(|p| !p.is_empty())
                        .unwrap_or_else(|| e.parent.display().to_string())
                } else if e.is_dir {
                    format!("{} · modified {date}", plural(e.child_count as u64, "item"))
                } else if !e.ext.is_empty() {
                    format!("{} · modified {date}", e.ext.to_uppercase())
                } else {
                    format!("File · modified {date}")
                };
                let row_bg = if selected {
                    t.colors.elevated
                } else {
                    t.colors.surface
                };
                ui!(a, t =>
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
                                Text(e.name.clone(), size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }),
                                Text(sub, size: t.type_scale.caption, color: t.colors.text_muted),
                            ]),
                            Container(w: 96.0, h: 6.0, rounded: 3.0, bg: t.colors.elevated, clip, child:
                                Row(w_full, h: 6.0, children: [
                                    Container(w: bar_w, h: 6.0, rounded: 3.0, bg: if e.is_dir { t.colors.accent } else { t.colors.info }),
                                ])
                            ),
                            Column(w: 78.0, gap: 1.0, items_end, children: [
                                Text(format_bytes(e.size), size: t.type_scale.caption, weight: SemiBold),
                                Text(format!("{pct:.1}%"), size: t.type_scale.caption, color: t.colors.text_muted),
                            ]),
                            if e.is_dir {
                                Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::ChevronRight, on_click: msg(ACT_EXPLORER_DRILL_BASE + i as u64))
                            }
                        ])
                    )
                )
            })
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
        let trunc_note = if idx.truncated {
            "Index capped at 200k entries"
        } else {
            "Click or ↑↓ to inspect · Enter or › to open"
        };
        kit::panel(arena, t, &subtitle, trunc_note, None, vlist)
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
    let kind_label = if e.is_dir {
        "Folder".to_string()
    } else if !e.ext.is_empty() {
        e.ext.to_uppercase()
    } else {
        "File".to_string()
    };
    let date = chrono::DateTime::from_timestamp(e.modified_unix, 0).map_or_else(
        || "Unknown".into(),
        |d| d.format("%Y-%m-%d %H:%M").to_string(),
    );
    let share = e.size as f32 / parent_total.max(1) as f32 * 100.0;
    let path_str = e.path.display().to_string();

    let stat_row = |arena: &mut UiArena, t: &EayTheme, k: &str, v: String| {
        ui!(arena, t =>
            Row(w_full, gap: t.space.sm, items_center, children: [
                Text(k, size: t.type_scale.caption, color: t.colors.text_muted),
                Container(grow: 1.0, min_w: 0.0),
                Text(v, size: t.type_scale.caption, weight: SemiBold),
            ])
        )
    };

    let r_size = stat_row(arena, t, "Size on disk", format_bytes(e.size));
    let r_share = stat_row(arena, t, "Share", format!("{share:.1}%"));
    let r_mod = stat_row(arena, t, "Modified", date);
    let r_items = if e.is_dir {
        Some(stat_row(
            arena,
            t,
            "Direct items",
            format!("{}", e.child_count),
        ))
    } else {
        None
    };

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
                    Text(e.name.clone(), size: t.type_scale.body, weight: SemiBold),
                    Badge(kind_label, tone: if e.is_dir { BadgeTone::Info } else { BadgeTone::Neutral }),
                ]),
            ]),
            Container(w_full, p: t.space.xs, rounded: t.radius.sm, bg: c.elevated, child:
                Text(path_str, size: t.type_scale.caption, color: c.text_muted)
            ),
            Column(w_full, gap: t.space.xs, children: [
                r_size,
                r_share,
                r_mod,
                if let Some(ri) = r_items { ri }
            ]),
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
                Button("Copy path", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::Copy, on_click: msg(ACT_EXPLORER_COPY_PATH)),
                Button("Scan from here", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::Search, on_click: msg(ACT_EXPLORER_SCAN_HERE)),
                Button("Backup to cloud", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::CloudUpload, on_click: msg(ACT_EXPLORER_BACKUP)),
                Button("Offload (free space)", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::Archive, on_click: msg(ACT_EXPLORER_OFFLOAD)),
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
