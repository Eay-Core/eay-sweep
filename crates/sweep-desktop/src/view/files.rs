use super::icons;
use super::kit::{self, ListRow};
use super::{SIDEBAR_W, parent_hint, plural, progress, rel, root_label};
use crate::worker::FilesState;
use crate::*;
use eayui_components::{
    Button, ButtonVariant, ColumnAlign, ControlSize, DataTable, Icon, IconKind, ItemGroup,
    SortDirection, TableColumn, TableRow, TextInput, ToggleGroup, ToggleGroupItem, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_application::use_cases::filter_files::{AgeFilter, MAX_MATCHES, MIN_SIZE, SizeFilter};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

/// Height of a compact table row.
const ROW_H: f32 = 30.0;
const SCROLL_FILES: u64 = 10;

/// Filter bar + search input, then either the scan's largest files (no filter/query) or the filtered listing.
pub fn view(app: &SweepApp, r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let filters = filter_bar(app, arena, t);
    let body = if app.files_filtered() {
        filtered(app, arena, t)
    } else {
        largest(r, arena, t)
    };
    ui!(arena, t => Column(w_full, gap: t.space.md, children: [filters, body]))
}

/// Shortens `text` in the middle to about `width` pixels, keeping the start and the file type.
/// Table cells wrap long text into the next row instead of cutting it off.
fn fit(text: &str, width: f32) -> String {
    // Estimated on the wide side for the small Inter face the table uses.
    let px = |c: char| match c {
        'i' | 'j' | 'l' | 't' | 'f' | 'r' | '.' | ',' | ' ' | '-' => 5.0,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 12.0,
        'a'..='z' => 7.6,
        '\0'..='\u{10ff}' => 9.2,
        _ => 14.0,
    };
    if text.chars().map(px).sum::<f32>() <= width {
        return text.to_string();
    }
    let take = |chars: &mut dyn Iterator<Item = char>, mut room: f32| -> Vec<char> {
        chars
            .take_while(|&c| {
                room -= px(c);
                room >= 0.0
            })
            .collect()
    };
    let room = (width - 12.0).max(40.0);
    let start = take(&mut text.chars(), room * 0.6);
    let end = take(&mut text.chars().rev(), room * 0.4);
    start
        .into_iter()
        .chain(['…'])
        .chain(end.into_iter().rev())
        .collect()
}

fn export_button(arena: &mut UiArena, t: &EayTheme) -> NodeId {
    ui!(arena, t =>
        Button("Export CSV", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_FILES_EXPORT))
    )
}

fn filter_bar(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let f = app.file_filter;
    let search_input = TextInput::new(app.files_query.as_str())
        .placeholder("Search files (name, path, ext:dmg, >100mb)…")
        .field_id(FIELD_FILES_SEARCH)
        .size(ControlSize::Sm)
        .build(arena, t);
    let search = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, items_center, children: [
            Icon(IconKind::Search, size: 15.0, color: t.colors.text_muted),
            Container(grow: 1.0, min_w: 0.0, child: search_input),
            if !app.files_query.is_empty() {
                Button("Clear search", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_FILES_CLEAR_QUERY))
            }
        ])
    );
    let size = ToggleGroup::new(SizeFilter::ALL.iter().enumerate().map(|(i, s)| {
        ToggleGroupItem::new(s.label(), f.size == *s, msg(ACT_SIZE_BASE + i as u64))
    }))
    .size(ControlSize::Sm)
    .build(arena, t);
    let age =
        ToggleGroup::new(AgeFilter::ALL.iter().enumerate().map(|(i, a)| {
            ToggleGroupItem::new(a.label(), f.age == *a, msg(ACT_AGE_BASE + i as u64))
        }))
        .size(ControlSize::Sm)
        .build(arena, t);
    let types = ToggleGroup::new(TYPE_CHOICES.iter().enumerate().map(|(i, c)| {
        ToggleGroupItem::new(
            c.map_or("All types", |c| c.label()),
            f.category == *c,
            msg(ACT_TYPE_BASE + i as u64),
        )
    }))
    .size(ControlSize::Sm)
    .build(arena, t);
    ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            search,
            Row(w_full, gap: t.space.sm, wrap, items_center, children: [size, age, types]),
        ])
    )
}

/// The filtered listing of files (full index when searching, else files of [`MIN_SIZE`] or more), selectable for the Trash.
fn filtered(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let intro = format!(
        "Looks at files of {} or more in {}, skipping .git and dependency/build folders.",
        format_bytes(MIN_SIZE),
        root_label(&app.root)
    );
    let (files, from_full_index) = app.file_matches_with_source();
    let files = if from_full_index {
        files
    } else {
        match app.worker.files_state(&app.root) {
            FilesState::Running { started, entries } => {
                let p = progress(arena, t, "Listing big files".into(), entries, started);
                let cancel = ui!(arena, t =>
                    Button("Cancel", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_FILES_CANCEL))
                );
                return kit::panel(arena, t, "Filtering files", &intro, Some(cancel), p);
            }
            FilesState::Ready(_) => files,
            state => {
                let title = match &state {
                    FilesState::Failed(e) => format!("Listing failed: {e}"),
                    FilesState::Cancelled => "Listing cancelled".into(),
                    _ => "Filter big files".into(),
                };
                let go = ui!(arena, t =>
                    Button("List files", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_FILES_REFRESH))
                );
                return kit::empty(arena, t, IconKind::Search, &title, &intro, vec![go]);
            }
        }
    };
    let refresh = ui!(arena, t =>
        Button("Refresh", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_FILES_REFRESH))
    );
    if files.is_empty() {
        return kit::empty(
            arena,
            t,
            IconKind::Check,
            "No files match",
            &format!("{intro} Try a wider size or age."),
            vec![refresh],
        );
    }
    let total: u64 = files.iter().map(|f| f.size).sum();
    let (n_sel, sel_bytes) = files
        .iter()
        .filter(|f| app.file_selected.contains(&f.path))
        .fold((0u64, 0u64), |(n, b), f| (n + 1, b + f.size));
    let busy = app.worker.running().contains(&app.root);
    let actions = ui!(arena, t =>
        Row(gap: t.space.xs, items_center, children: [
            Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: n_sel == 0, on_click: msg(ACT_FILES_CLEAR)),
            export_button(arena, t),
            refresh,
            Button(
                if n_sel == 0 { "Move to Trash".to_string() } else { format!("Move {n_sel} to Trash · {}", format_bytes(sel_bytes)) },
                variant: ButtonVariant::Danger,
                size: ControlSize::Sm,
                disabled: n_sel == 0 || busy,
                on_click: msg(ACT_FILES_TRASH_OPEN),
            ),
        ])
    );
    let list_h = ((files.len() + 1) as f32 * ROW_H).min((arena.viewport_height - 360.0).max(280.0));
    let count = files.len();
    // Sidebar, page and card padding, the fixed columns and the cells' own padding.
    let sidebar = if app.sidebar_collapsed {
        64.0
    } else {
        SIDEBAR_W
    };
    let text_w = (arena.viewport_width - sidebar - 64.0 - 40.0 - 230.0) / 2.0 - 28.0;
    let body = {
        let (files, root, selected) = (files.clone(), app.root.clone(), &app.file_selected);
        let order = ExplorerSort::ALL
            .iter()
            .position(|s| *s == app.files_sort)
            .unwrap_or(0);
        let sort = |s: ExplorerSort| {
            let i = ExplorerSort::ALL.iter().position(|x| *x == s).unwrap_or(0);
            msg(ACT_FILES_SORT_BASE + i as u64)
        };
        // Column and direction, in the order of `ExplorerSort::ALL`.
        let (col, dir) = [
            (2, SortDirection::Desc),
            (0, SortDirection::Asc),
            (3, SortDirection::Desc),
        ][order];
        // Rows are made only while visible, so the table stays light however long it is.
        DataTable::indexed(
            [
                TableColumn::new("Name").sortable(sort(ExplorerSort::NameAsc)),
                TableColumn::new("Folder").muted(true),
                TableColumn::new("Size")
                    .width(110.0)
                    .align(ColumnAlign::Right)
                    .sortable(sort(ExplorerSort::SizeDesc)),
                TableColumn::new("Modified")
                    .width(120.0)
                    .muted(true)
                    .sortable(sort(ExplorerSort::ModifiedDesc)),
            ],
            count,
            move |i| {
                let f = &files[i];
                let name = f.path.file_name().map_or_else(
                    || f.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let date = chrono::DateTime::from_timestamp(f.modified_unix, 0)
                    .map_or_else(|| "unknown".into(), |d| d.format("%Y-%m-%d").to_string());
                let toggle = msg(ACT_FILE_BASE + i as u64);
                TableRow::new([
                    fit(&name, text_w),
                    fit(&parent_hint(&f.path, &root), text_w),
                    format_bytes(f.size),
                    date,
                ])
                .select_actions(toggle, msg(ACT_FILE_RANGE_BASE + i as u64))
                .on_click(toggle)
                .selected(selected.contains(&f.path))
            },
        )
        .id(SCROLL_FILES)
        .fixed_height(list_h, SCROLL_FILES)
        .compact(true)
        .sort(col, dir)
        .selected_count(n_sel as usize)
        .selectable_indeterminate(
            n_sel as usize == count,
            n_sel > 0,
            msg(ACT_FILES_SELECT_ALL),
        )
        .build(arena, t)
    };
    let capped = if files.len() == MAX_MATCHES {
        "The largest matches"
    } else {
        "All matches"
    };
    let source_note = if from_full_index {
        "from full file index (all sizes)"
    } else {
        "files ≥ 10 MB"
    };
    kit::panel(
        arena,
        t,
        &format!(
            "{} · {}",
            plural(files.len() as u64, "file"),
            format_bytes(total)
        ),
        &format!(
            "{capped}, {source_note}. Pick files to move to the Trash; Shift-click a box to pick a range."
        ),
        Some(actions),
        body,
    )
}

/// The largest individual files under the root, biggest first: name, folder, size.
fn largest(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    if r.largest_files.is_empty() {
        return kit::empty(
            arena,
            t,
            IconKind::File,
            "No files here",
            "This folder has no files of its own or in its subfolders.",
            Vec::new(),
        );
    }
    let mut rows = Vec::new();
    for (i, f) in r.largest_files.iter().enumerate() {
        let name = f
            .path
            .file_name()
            .map_or_else(|| rel(r, &f.path), |n| n.to_string_lossy().into_owned());
        let folder = f
            .path
            .parent()
            .map(|p| rel(r, p))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "this folder".into());
        let reveal_btn = Button::new("Reveal")
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .leading_icon(IconKind::ExternalLink)
            .on_click(msg(ACT_REVEAL_LARGEST_BASE + i as u64))
            .build(arena, t);
        let explore_btn = Button::new("Explorer")
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .leading_icon(IconKind::FolderOpen)
            .on_click(msg(ACT_EXPLORE_LARGEST_BASE + i as u64))
            .build(arena, t);
        let (icon, tint) = icons::file_icon(&f.path);
        let mut row = ListRow::new(icon, &name, &folder);
        row.tint = tint;
        row.trailing = vec![
            kit::amount(arena, t, format_bytes(f.bytes)),
            explore_btn,
            reveal_btn,
        ];
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    let total: u64 = r.largest_files.iter().map(|f| f.bytes).sum();
    let export = export_button(arena, t);
    kit::panel(
        arena,
        t,
        "Largest files",
        &format!(
            "{} taking {} together. Pick a size, age or type above to filter and clean.",
            plural(r.largest_files.len() as u64, "file"),
            format_bytes(total)
        ),
        Some(export),
        list,
    )
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn long_names_keep_their_start_and_type() {
        assert_eq!(fit("short.mp4", 200.0), "short.mp4");
        let long = fit(&format!("{}.mp4", "meeting-".repeat(20)), 200.0);
        assert!(long.starts_with("meeting-") && long.contains('…') && long.ends_with(".mp4"));
        assert!(long.chars().count() < 40);
        assert!(fit(&"文件".repeat(40), 200.0).chars().count() < 16);
    }
}
