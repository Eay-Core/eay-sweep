use super::icons;
use super::kit;
use super::{SIDEBAR_W, fmt_count, plural, progress, root_label};
use crate::worker::DupState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, Icon, IconKind,
    ProgressBar, VirtualList, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_application::use_cases::find_duplicates::{STAGE_FULL, STAGE_LIST};
use sweep_domain::entities::duplicates::DuplicateReport;
use sweep_domain::value_objects::byte_size::format_bytes;

const ROW_H: f32 = 44.0;
const SCROLL_DUPES: u64 = 9;

/// One line of the flattened list: a group header or one copy (`flat` = action index).
enum Line {
    Head(usize),
    File { g: usize, f: usize, flat: usize },
}

/// Search controls, progress, or the groups of identical files with Smart Select.
pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let intro = format!(
        "Compares files of {} or more in {}: same size, then the first 8 KB, then a full BLAKE3 hash. \
         Dependency/build folders, .git and hard links are skipped.",
        format_bytes(DUP_MIN_SIZE),
        root_label(&app.root)
    );
    match app.worker.dup_state(&app.root) {
        DupState::Running {
            started,
            stage,
            done,
            total,
        } => {
            let (what, step) = match stage {
                STAGE_LIST => ("Listing files".to_string(), "Step 1 of 3"),
                STAGE_FULL => (
                    format!(
                        "Hashing full contents · {} of {}",
                        fmt_count(done),
                        fmt_count(total)
                    ),
                    "Step 3 of 3",
                ),
                _ => (
                    format!(
                        "Comparing first 8 KB · {} of {}",
                        fmt_count(done),
                        fmt_count(total)
                    ),
                    "Step 2 of 3",
                ),
            };
            let entries = if stage == STAGE_LIST { done } else { 0 };
            let p = progress(arena, t, what, entries, started);
            let bar_w =
                (arena.viewport_width - SIDEBAR_W - 2.0 * t.space.sm - 2.0 * t.space.lg - 32.0)
                    .max(200.0);
            let ratio = if total > 0 {
                done as f32 / total as f32
            } else {
                0.0
            };
            let header = ui!(arena, t =>
                Row(w_full, justify_between, items_center, children: [
                    Text(format!("Finding duplicates · {step}"), size: t.type_scale.small, weight: SemiBold),
                    Button("Cancel", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_DUP_CANCEL)),
                ])
            );
            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    header,
                    if stage != STAGE_LIST {
                        ProgressBar(bar_w, ratio)
                    }
                    p,
                ])
            )
        }
        DupState::Ready(report) => results(app, &report, arena, t),
        state => {
            let (title, desc) = match &state {
                DupState::Failed(e) => ("Search failed", format!("{e}. {intro}")),
                DupState::Cancelled => ("Search cancelled", intro),
                _ => ("Find duplicate files", intro),
            };
            let find = ui!(arena, t =>
                Button("Find duplicates", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_DUP_FIND))
            );
            kit::empty(arena, t, IconKind::Copy, title, &desc, vec![find])
        }
    }
}

fn results(app: &SweepApp, r: &DuplicateReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    if r.groups.is_empty() {
        let again = ui!(arena, t =>
            Button("Search again", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_DUP_FIND))
        );
        return kit::empty(
            arena,
            t,
            IconKind::Check,
            "No duplicates found",
            &format!(
                "{} of {} or more compared; every one is unique.",
                plural(r.files_compared, "file"),
                format_bytes(r.min_size)
            ),
            vec![again],
        );
    }
    let mut lines = Vec::new();
    let mut flat = 0;
    for (g, group) in r.groups.iter().enumerate() {
        lines.push(Line::Head(g));
        for f in 0..group.files.len() {
            lines.push(Line::File { g, f, flat });
            flat += 1;
        }
    }
    let (n_sel, sel_bytes) = r
        .groups
        .iter()
        .flat_map(|g| g.files.iter().map(move |f| (f, g.size)))
        .filter(|(f, _)| app.dup_selected.contains(&f.path))
        .fold((0u64, 0u64), |(n, b), (_, s)| (n + 1, b + s));
    let busy = app.worker.running().contains(&app.root);
    let list_h =
        kit::list_height(lines.len(), ROW_H).min((arena.viewport_height - 300.0).max(280.0));
    let rel = |p: &std::path::Path| p.strip_prefix(&r.root).unwrap_or(p).display().to_string();

    let actions = ui!(arena, t =>
        Row(gap: t.space.xs, items_center, children: [
            Button("Keep oldest", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_DUP_KEEP_OLDEST)),
            Button("Keep newest", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_DUP_KEEP_NEWEST)),
            Button("Clear", variant: ButtonVariant::Ghost, size: ControlSize::Sm, disabled: n_sel == 0, on_click: msg(ACT_DUP_CLEAR)),
            Button("Export CSV", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_DUP_EXPORT)),
            Button("Search again", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_DUP_FIND)),
            Button(
                if n_sel == 0 { "Move to Trash".to_string() } else { format!("Move {n_sel} to Trash · {}", format_bytes(sel_bytes)) },
                variant: ButtonVariant::Danger,
                size: ControlSize::Sm,
                disabled: n_sel == 0 || busy,
                on_click: msg(ACT_DUP_TRASH_OPEN),
            ),
        ])
    );
    let body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Text(
                "Smart Select marks every copy except the one to keep; one copy always stays. \
                 Copies made on APFS may share storage, so freed space can be smaller.",
                color: c.text_muted,
                size: t.type_scale.caption,
            ),
            // Only visible rows are built: a big folder can hold thousands of copies.
            VirtualList(lines.len(), ROW_H, list_h, SCROLL_DUPES, |a: &mut UiArena, t: &EayTheme, i: usize| {
                match lines[i] {
                    Line::Head(g) => {
                        let g = &r.groups[g];
                        let (icon, tint) = g
                            .files
                            .first()
                            .map(|f| icons::file_icon(&f.path))
                            .unwrap_or((IconKind::Copy, None));
                        let icon_color = tint.unwrap_or(c.text_muted);
                        ui!(a, t =>
                            Row(h: ROW_H, w_full, items_center, gap: t.space.sm, px: t.space.sm, children: [
                                Icon(icon, size: 16.0, color: icon_color),
                                Container(grow: 1.0, min_w: 0.0, child: Text(
                                    format!("{} × {} copies", format_bytes(g.size), g.files.len()),
                                    size: t.type_scale.small,
                                    weight: SemiBold,
                                )),
                                Badge(format!("{} reclaimable", format_bytes(g.wasted())), tone: BadgeTone::Warning),
                            ])
                        )
                    }
                    Line::File { g, f, flat } => {
                        let group = &r.groups[g];
                        let file = &group.files[f];
                        let checked = app.dup_selected.contains(&file.path);
                        let kept = group.files.iter().filter(|x| !app.dup_selected.contains(&x.path)).count();
                        ui!(a, t =>
                            Container(h: ROW_H, w_full, px: t.space.lg, child: Checkbox(
                                if checked { CheckboxState::Checked } else { CheckboxState::Unchecked },
                                label: rel(&file.path),
                                description: modified(file.modified_unix, !checked && kept == 1),
                                disabled: !checked && kept == 1,
                                anim_id: 2_000_000 + flat as u64,
                                on_click: msg(ACT_DUP_FILE_BASE + flat as u64),
                            ))
                        )
                    }
                }
            }),
        ])
    );
    kit::panel(
        arena,
        t,
        &format!("{} in duplicates", format_bytes(r.wasted_bytes())),
        &format!(
            "{} with copies · {} compared",
            plural(r.groups.len() as u64, "file"),
            plural(r.files_compared, "file")
        ),
        Some(actions),
        body,
    )
}

/// `Modified 2024-03-01`, plus a note on the copy that must stay.
fn modified(unix: i64, last_copy: bool) -> String {
    let date = chrono::DateTime::from_timestamp(unix, 0)
        .map_or_else(|| "unknown".into(), |d| d.format("%Y-%m-%d").to_string());
    if last_copy {
        format!("Modified {date} · kept (last copy)")
    } else {
        format!("Modified {date}")
    }
}
