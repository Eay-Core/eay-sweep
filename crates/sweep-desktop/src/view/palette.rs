//! Command palette and global file search (`Cmd/Ctrl+K`).

use super::*;
use crate::*;

/// Actionable items shown inside the `CommandPalette`.
pub fn palette_items(app: &SweepApp) -> Vec<CommandItem<'static>> {
    let mut items = vec![
        CommandItem::new("Overview", msg(ACT_PAGE_BASE + PAGE_OVERVIEW as u64))
            .detail("Disk summary, charts & treemap"),
        CommandItem::new("Storage map", msg(ACT_PAGE_BASE + PAGE_MAP as u64))
            .detail("Every folder and file as a block"),
        CommandItem::new("Explorer", msg(ACT_PAGE_BASE + PAGE_EXPLORER as u64))
            .detail("Storage browser with inspector & quick actions"),
        CommandItem::new("Largest files", msg(ACT_PAGE_BASE + PAGE_FILES as u64))
            .detail("Smart size, age, and type filter"),
        CommandItem::new("Junk cleaner", msg(ACT_PAGE_BASE + PAGE_JUNK as u64))
            .detail("Caches & rebuildable build folders"),
        CommandItem::new("Duplicates", msg(ACT_PAGE_BASE + PAGE_DUPLICATES as u64))
            .detail("Find identical files and keep one"),
        CommandItem::new("Git repos", msg(ACT_PAGE_BASE + PAGE_REPOS as u64))
            .detail("Clean dormant repository build output"),
        CommandItem::new("Processes & Ports", msg(ACT_PAGE_BASE + PAGE_SYSTEM as u64))
            .detail("RAM/Swap gauges, top processes & listening ports"),
        CommandItem::new("Dev & AI caches", msg(ACT_PAGE_BASE + PAGE_DEV_DEEP as u64))
            .detail("Ollama, HuggingFace, Xcode, Docker & global caches"),
        CommandItem::new("Clutter sweep", msg(ACT_PAGE_BASE + PAGE_CLUTTER as u64))
            .detail("Screenshots, empty folders, 0-byte files & broken links"),
        CommandItem::new("Uninstaller", msg(ACT_PAGE_BASE + PAGE_APPS as u64))
            .detail("Remove apps with matched leftovers"),
        CommandItem::new("AI Organize", msg(ACT_PAGE_BASE + PAGE_ORGANIZE as u64))
            .detail("Dry-run ActionPlan organizer"),
        CommandItem::new("Rules & MCP", msg(ACT_PAGE_BASE + PAGE_RULES as u64))
            .detail("Cleanup rules and access for AI tools"),
        CommandItem::new("Backup", msg(ACT_PAGE_BASE + PAGE_BACKUP as u64))
            .detail("Copy or offload to a drive or cloud storage"),
        CommandItem::new("Preferences", msg(ACT_PAGE_BASE + PAGE_PREFS as u64))
            .detail("Theme, excluded folders, notifications, updates"),
        CommandItem::new("Trash", msg(ACT_PAGE_BASE + PAGE_TRASH as u64))
            .detail("Inspect and empty Trash"),
        CommandItem::new("History & Undo", msg(ACT_PAGE_BASE + PAGE_HISTORY as u64))
            .detail("Restore earlier cleanups"),
        CommandItem::new("Scan current folder", msg(ACT_SCAN)).detail("Refresh disk report"),
        CommandItem::new("Scan Git repositories", msg(ACT_REPOS_SCAN))
            .detail("Find dormant repo build folders"),
        CommandItem::new("Scan installed apps", msg(ACT_APPS_SCAN))
            .detail("Find apps & matching leftovers"),
        CommandItem::new("Smart local tidy", msg(ACT_PLAN_LOCAL))
            .detail("Draft category organize plan"),
        CommandItem::new("Ask eay-core AI", msg(ACT_PLAN_AI))
            .detail("Draft AI ActionPlan via localhost:20129"),
        CommandItem::new("Choose folder...", msg(ACT_PICK_FOLDER)).detail("Open folder picker"),
        CommandItem::new("Toggle Dark / Light theme", msg(ACT_THEME_TOGGLE))
            .detail("Switch Obsidian Dark / Alabaster Light"),
    ];
    for i in 0..app.drives.len().min(6) {
        let label = match i {
            0 => "Open drive #1",
            1 => "Open drive #2",
            2 => "Open drive #3",
            3 => "Open drive #4",
            4 => "Open drive #5",
            _ => "Open drive #6",
        };
        items.push(
            CommandItem::new(label, msg(ACT_DRIVE_BASE + i as u64)).detail("Scan mounted drive"),
        );
    }
    items
}

/// Resolves the action ID at `selected` in the combined Global Search + Command palette.
pub fn palette_resolved_action(app: &SweepApp, selected: usize) -> Option<ActionId> {
    let mut actions: Vec<ActionId> = Vec::new();
    let file_hits = app.palette_file_hits();
    for i in 0..file_hits.len() {
        actions.push(ACT_PALETTE_FILE_BASE + i as u64);
    }
    let cmds = palette_items(app);
    for cmd in filter_commands(&cmds, &app.palette_query)
        .into_iter()
        .take(12)
    {
        actions.push(cmd.action_id);
    }
    if actions.is_empty() {
        None
    } else {
        Some(actions[selected.min(actions.len() - 1)])
    }
}

/// Global instant search & command launcher (`Cmd/Ctrl+K`): searches indexed files/folders
/// (supporting `ext:dmg`, `*.pdf`, `>100mb`, `is:dir`) alongside pages & commands.
pub(super) fn global_search_modal(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let file_hits = app.palette_file_hits();
    let cmds = palette_items(app);
    let filtered_cmds: Vec<_> = filter_commands(&cmds, &app.palette_query)
        .into_iter()
        .take(if file_hits.is_empty() { 10 } else { 6 })
        .collect();
    let total_rows = file_hits.len() + filtered_cmds.len();
    let active_idx = if total_rows == 0 {
        0
    } else {
        app.palette_selected.min(total_rows - 1)
    };

    let mut rows: Vec<NodeId> = Vec::new();
    if !file_hits.is_empty() {
        rows.push(ui!(arena, t =>
            Container(px: t.space.sm, pt: t.space.xs, pb: 2.0, child:
                Text("FILES & FOLDERS", size: t.type_scale.caption, weight: SemiBold, color: c.text_muted)
            )
        ));
        for (i, entry) in file_hits.iter().enumerate() {
            let selected = i == active_idx;
            let (icon, tint) = if entry.is_dir {
                (IconKind::Folder, Some(c.accent))
            } else {
                icons::file_icon(&entry.path)
            };
            let folder_hint = parent_hint(&entry.path, &app.root);
            let size_label = format_bytes(entry.size);
            let bg = if selected { c.elevated } else { c.surface };
            rows.push(ui!(arena, t =>
                Container(
                    w_full,
                    px: t.space.sm,
                    py: t.space.xs,
                    rounded: t.radius.md,
                    bg: bg,
                    on_click: msg(ACT_PALETTE_FILE_BASE + i as u64),
                    child: Row(w_full, gap: t.space.sm, items_center, children: [
                        Icon(icon, size: 16.0, color: tint.unwrap_or(c.text_muted)),
                        Column(grow: 1.0, min_w: 0.0, gap: 1.0, children: [
                            Text(entry.name.clone(), size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }, max_lines: 1),
                            Text(folder_hint, size: t.type_scale.caption, color: c.text_muted, max_lines: 1),
                        ]),
                        Badge(entry.kind_label(), tone: BadgeTone::Neutral),
                        Text(size_label, size: t.type_scale.caption, weight: SemiBold, color: c.text_secondary),
                        Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::ExternalLink, on_click: msg(ACT_PALETTE_REVEAL_BASE + i as u64)),
                        Button("", variant: ButtonVariant::Ghost, size: ControlSize::Sm, leading_icon: IconKind::Copy, on_click: msg(ACT_PALETTE_COPY_BASE + i as u64)),
                    ])
                )
            ));
        }
    }

    if !filtered_cmds.is_empty() {
        rows.push(ui!(arena, t =>
            Container(px: t.space.sm, pt: t.space.xs, pb: 2.0, child:
                Text("PAGES & COMMANDS", size: t.type_scale.caption, weight: SemiBold, color: c.text_muted)
            )
        ));
        for (j, cmd) in filtered_cmds.iter().enumerate() {
            let selected = file_hits.len() + j == active_idx;
            let bg = if selected { c.elevated } else { c.surface };
            let detail = cmd.detail.unwrap_or("");
            rows.push(ui!(arena, t =>
                Container(
                    w_full,
                    px: t.space.sm,
                    py: t.space.xs,
                    rounded: t.radius.md,
                    bg: bg,
                    on_click: msg(cmd.action_id),
                    child: Row(w_full, gap: t.space.sm, items_center, children: [
                        Icon(IconKind::ChevronRight, size: 14.0, color: if selected { c.accent } else { c.text_muted }),
                        Text(cmd.label, size: t.type_scale.small, weight: if selected { FontWeight::SemiBold } else { FontWeight::Medium }),
                        Container(grow: 1.0, min_w: 0.0, child:
                            Text(detail, size: t.type_scale.caption, color: c.text_muted)
                        ),
                    ])
                )
            ));
        }
    }

    if total_rows == 0 {
        rows.push(ui!(arena, t =>
            Container(w_full, p: t.space.lg, child:
                Text("No matching files or commands. Try ext:dmg, >100mb, or is:dir.", size: t.type_scale.small, color: c.text_muted)
            )
        ));
    }

    let index_status = match app.worker.index_state(&app.root) {
        IndexState::Running { entries, .. } => format!("Indexing… {} items", fmt_count(entries)),
        IndexState::Ready(idx) => {
            let n = fmt_count(idx.len() as u64);
            if idx.truncated() {
                format!("Indexed the first {n} items")
            } else {
                format!("Indexed {n} items")
            }
        }
        IndexState::Failed(e) => format!("Index error: {e}"),
        IndexState::Cancelled => "Index cancelled".into(),
        IndexState::Idle => "File search starts after the scan".into(),
    };

    let list_col = div().col().w_full().gap(2.0).children(rows).build(arena);
    let modal_w = (arena.viewport_width - 64.0).clamp(420.0, 680.0);
    let search_input = TextInput::new(app.palette_query.as_str())
        .placeholder("Search files (ext:dmg, >100mb, is:dir) or jump to page…")
        .field_id(FIELD_PALETTE)
        .size(ControlSize::Sm)
        .build(arena, t);
    if app.palette_focus.take() {
        arena.focus_auto_field(FIELD_PALETTE);
    }
    let modal_card = ui!(arena, t =>
        Container(
            w: modal_w,
            max_h: (arena.viewport_height - 140.0).max(260.0),
            bg: c.surface,
            border: (1.0, c.border_strong),
            rounded: t.radius.lg,
            p: t.space.md,
            gap: t.space.sm,
            clip,
            child: Column(w_full, gap: t.space.sm, children: [
                Row(w_full, gap: t.space.sm, items_center, children: [
                    Icon(IconKind::Search, size: 16.0, color: c.accent),
                    Container(grow: 1.0, min_w: 0.0, child: search_input),
                    Button("Esc", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_PALETTE_CLOSE)),
                ]),
                Container(w_full, max_h: (arena.viewport_height - 260.0).max(160.0), scroll_y: 99, clip, child: list_col),
                Row(w_full, gap: t.space.sm, items_center, children: [
                    Text(index_status, size: t.type_scale.caption, color: c.text_muted),
                    Container(grow: 1.0, min_w: 0.0),
                    Text("↑↓ navigate · Enter open in Explorer", size: t.type_scale.caption, color: c.text_muted),
                ]),
            ])
        )
    );
    ui!(arena, t =>
        Container(
            absolute,
            inset: (Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            z_index: 250,
            bg: eayui_core::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.55 },
            on_click: msg(ACT_PALETTE_CLOSE),
            child: Column(w_full, h_full, items_center, pt: 72.0, children: [modal_card])
        )
    )
}
