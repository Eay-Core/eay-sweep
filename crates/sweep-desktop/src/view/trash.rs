use super::{card, fda_banner, plural, progress, rel};
use crate::worker::RootState;
use crate::*;
use eayui_components::{Button, ButtonVariant, ControlSize, ui};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

const ITEMS: usize = 12;

/// Trash size and contents (needs Full Disk Access to read) plus a permanent Empty Trash,
/// which works without it because Finder does the deleting.
pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let Some(trash) = trash_dir() else {
        let body = ui!(arena, t => Text("The Trash page is only available on macOS for now.", color: c.text_muted));
        return card(arena, t, "Trash", body);
    };
    let state = app.worker.state(&trash);
    let empty_btn = |arena: &mut UiArena, enabled: bool| {
        ui!(arena, t =>
            Button(
                "Empty Trash…",
                variant: ButtonVariant::Danger,
                size: ControlSize::Sm,
                disabled: !enabled,
                on_click: ACT_EMPTY_TRASH_OPEN,
            )
        )
    };
    let body = match &state {
        RootState::Ready {
            report, rescanning, ..
        } if report.unreadable.first() == Some(&trash) => {
            let btn = empty_btn(arena, rescanning.is_none());
            let banner = fda_banner(
                arena,
                t,
                "macOS keeps the Trash private, so its size can't be shown yet.",
            );
            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    banner,
                    Text("You can still empty it: Finder does the deleting, no extra access needed.", size: t.type_scale.small, color: c.text_muted),
                    btn,
                ])
            )
        }
        RootState::Ready {
            report, rescanning, ..
        } => {
            let btn = empty_btn(arena, rescanning.is_none() && report.total_bytes > 0);
            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    Row(w_full, items_center, justify_between, children: [
                        Column(gap: 2.0, children: [
                            Text(format_bytes(report.total_bytes), size: t.type_scale.title, weight: Bold),
                            Text(
                                format!("{} · {} items", plural(report.file_count, "file"), report.children.len()),
                                size: t.type_scale.small,
                                color: c.text_muted,
                            ),
                        ]),
                        btn,
                    ]),
                    for item in report.children.iter().take(ITEMS) {
                        Row(w_full, justify_between, gap: t.space.md, children: [
                            Text(rel(report, &item.path), size: t.type_scale.small, no_wrap: true),
                            Text(format_bytes(item.bytes), size: t.type_scale.small, color: c.text_muted),
                        ])
                    }
                    Text(
                        "Emptying deletes everything here permanently. To restore a single item, open the Trash in Finder.",
                        size: t.type_scale.caption,
                        color: c.text_muted,
                    ),
                ])
            )
        }
        RootState::Scanning { started, entries } => {
            progress(arena, t, "Checking the Trash".into(), *entries, *started)
        }
        RootState::Cleaning { started } => {
            progress(arena, t, "Emptying the Trash".into(), 0, *started)
        }
        RootState::Failed(e) => {
            ui!(arena, t => Text(format!("Couldn't check the Trash: {e}"), color: c.danger))
        }
        RootState::Idle | RootState::Cancelled => {
            let btn = empty_btn(arena, true);
            ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, children: [
                    Button("Check size", variant: ButtonVariant::Secondary, size: ControlSize::Sm, on_click: ACT_PAGE_BASE + PAGE_TRASH as u64),
                    btn,
                ])
            )
        }
    };
    card(arena, t, "Trash", body)
}
