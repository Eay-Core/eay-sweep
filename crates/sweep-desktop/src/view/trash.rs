use super::kit::{self, ListRow};
use super::{fda_banner, fmt_count, progress, rel};
use crate::worker::RootState;
use crate::*;
use eayui_components::{Button, ButtonVariant, ControlSize, IconKind, ItemGroup, StatTile, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

const ITEMS: usize = 12;
const SUBTITLE: &str = "Space comes back only after the Trash is emptied. Use History & Undo to restore what eay-sweep moved here.";

/// Trash size and contents (needs Full Disk Access to read) plus a permanent Empty Trash,
/// which works without it because Finder does the deleting.
pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let Some(trash) = trash_dir() else {
        return kit::empty(
            arena,
            t,
            IconKind::Trash,
            "Trash folder not found",
            "eay-sweep couldn't work out where this system keeps its Trash.",
            Vec::new(),
        );
    };
    let state = app.worker.state(&trash);
    let can_empty = match &state {
        RootState::Ready {
            report, rescanning, ..
        } => {
            rescanning.is_none()
                && (report.total_bytes > 0 || report.unreadable.first() == Some(&trash))
        }
        RootState::Idle | RootState::Cancelled | RootState::Failed(_) => true,
        _ => false,
    };
    let empty_btn = ui!(arena, t =>
        Button("Empty Trash…", variant: ButtonVariant::Danger, size: ControlSize::Sm, disabled: !can_empty, on_click: msg(ACT_EMPTY_TRASH_OPEN))
    );
    let body = match &state {
        RootState::Ready { report, .. } if report.unreadable.first() == Some(&trash) => fda_banner(
            arena,
            t,
            "macOS keeps the Trash private, so its size can't be shown yet. You can still empty it: Finder does the deleting.",
        ),
        RootState::Ready { report, .. } if report.total_bytes == 0 => kit::empty(
            arena,
            t,
            IconKind::Check,
            "The Trash is empty",
            "Nothing to free up here.",
            Vec::new(),
        ),
        RootState::Ready { report, .. } => {
            let mut rows = Vec::new();
            for item in report.children.iter().take(ITEMS) {
                let is_file = report.largest_files.iter().any(|f| f.path == item.path);
                let name = rel(report, &item.path);
                let mut row = ListRow::new(
                    if is_file {
                        IconKind::File
                    } else {
                        IconKind::Folder
                    },
                    &name,
                    "",
                );
                row.trailing = vec![kit::amount(arena, t, format_bytes(item.bytes))];
                rows.push(row.build(arena, t));
            }
            let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
            let more = report.children.len().saturating_sub(ITEMS);
            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    Row(w_full, gap: t.space.md, wrap, children: [
                        Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("In the Trash", format_bytes(report.total_bytes))),
                        Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Items", fmt_count(report.children.len() as u64))),
                        Container(grow: 1.0, basis: 0.0, min_w: 170.0, child: StatTile("Files inside", fmt_count(report.file_count))),
                    ]),
                    list,
                    if more > 0 {
                        Text(format!("+{more} smaller items"), size: t.type_scale.caption, color: t.colors.text_muted)
                    }
                ])
            )
        }
        RootState::Scanning {
            started, entries, ..
        } => progress(arena, t, "Checking the Trash".into(), *entries, *started),
        RootState::Cleaning { started } => {
            progress(arena, t, "Emptying the Trash".into(), 0, *started)
        }
        RootState::Failed(e) => kit::empty(
            arena,
            t,
            IconKind::AlertTriangle,
            "Couldn't check the Trash",
            e,
            Vec::new(),
        ),
        RootState::Idle | RootState::Cancelled => {
            let check = ui!(arena, t =>
                Button("Check size", variant: ButtonVariant::Secondary, size: ControlSize::Sm, on_click: msg(ACT_PAGE_BASE + PAGE_TRASH as u64))
            );
            kit::empty(
                arena,
                t,
                IconKind::Search,
                "How big is the Trash?",
                "Check its size before emptying it.",
                vec![check],
            )
        }
    };
    kit::panel(arena, t, "Trash", SUBTITLE, Some(empty_btn), body)
}
