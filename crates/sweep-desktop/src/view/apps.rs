//! App Uninstaller & Leftover Cleaner: inspect installed apps with matched cache/data leftovers.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::AppsState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Chart, ChartKind, ChartPoint, ControlSize, IconKind,
    ItemGroup, TextInput, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    match app.worker.apps_state() {
        AppsState::Idle => {
            let scan_btn = ui!(arena, t =>
                Button("Scan installed apps", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_APPS_SCAN))
            );
            kit::empty(
                arena,
                t,
                IconKind::Package,
                "Uninstall apps with their leftovers",
                "Lists installed apps alongside matching Caches, Application Support, Preferences, Logs, and AppData folders. Everything moves to Trash first.",
                vec![scan_btn],
            )
        }
        AppsState::Running { started } => progress(
            arena,
            t,
            "Scanning installed apps & leftovers".into(),
            0,
            started,
        ),
        AppsState::Ready(apps) => {
            if apps.is_empty() {
                let rescan = ui!(arena, t =>
                    Button("Scan again", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_APPS_SCAN))
                );
                return kit::empty(
                    arena,
                    t,
                    IconKind::Package,
                    "No desktop apps found",
                    "Standard app folders were empty or unreadable.",
                    vec![rescan],
                );
            }

            let q = app.app_query.trim().to_ascii_lowercase();
            let filtered: Vec<_> = apps
                .iter()
                .enumerate()
                .filter(|(_, a)| {
                    if q.is_empty() {
                        return true;
                    }
                    a.name.to_ascii_lowercase().contains(&q)
                        || a.bundle_id
                            .as_deref()
                            .is_some_and(|b| b.to_ascii_lowercase().contains(&q))
                })
                .collect();

            let rows: Vec<NodeId> = filtered
                .iter()
                .map(|(i, installed)| {
                    let meta = match (&installed.version, &installed.bundle_id) {
                        (Some(v), Some(bid)) => format!("v{v} · {bid}"),
                        (Some(v), None) => format!("v{v}"),
                        (None, Some(bid)) => bid.clone(),
                        (None, None) => installed.app_path.display().to_string(),
                    };
                    let desc = if installed.leftovers.is_empty() {
                        meta
                    } else {
                        format!(
                            "{meta} · {} ({})",
                            plural(installed.leftovers.len() as u64, "leftover"),
                            format_bytes(installed.leftover_bytes())
                        )
                    };
                    let mut trailing = Vec::new();
                    if !installed.leftovers.is_empty() {
                        trailing.push(ui!(arena, t =>
                            Badge(
                                format!("+{}", format_bytes(installed.leftover_bytes())),
                                tone: BadgeTone::Warning,
                            )
                        ));
                    }
                    trailing.push(kit::amount(arena, t, format_bytes(installed.total_bytes())));
                    trailing.push(
                        Button::new("Reveal")
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .leading_icon(IconKind::ExternalLink)
                            .on_click(msg(ACT_REVEAL_APP_BASE + *i as u64))
                            .build(arena, t),
                    );
                    trailing.push(ui!(arena, t =>
                        Button(
                            "Remove",
                            variant: ButtonVariant::Outline,
                            size: ControlSize::Sm,
                            on_click: msg(ACT_APP_TRASH_BASE + *i as u64),
                        )
                    ));
                    let (icon, tint) =
                        icons::app_icon(&installed.name, installed.bundle_id.as_deref());
                    let mut row = ListRow::new(icon, &installed.name, &desc);
                    row.tint = tint;
                    row.trailing = trailing;
                    row.build(arena, t)
                })
                .collect();

            let search = TextInput::new(app.app_query.as_str())
                .placeholder("Filter installed apps or bundle ID...")
                .field_id(FIELD_APP_SEARCH)
                .width(280.0)
                .size(ControlSize::Sm)
                .build(arena, t);
            let toolbar = ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                    search,
                    Button("Rescan apps", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_APPS_SCAN)),
                ])
            );

            let c = &t.colors;
            let avail = (arena.viewport_width
                - super::SIDEBAR_W
                - 2.0 * t.space.sm
                - 2.0 * t.space.lg
                - 32.0)
                .max(280.0);
            let chart_points: Vec<ChartPoint> = filtered
                .iter()
                .take(8)
                .map(|(_, a)| {
                    ChartPoint::new(
                        a.name.as_str(),
                        (a.total_bytes() as f64 / 1_048_576.0).round() as f32,
                    )
                    .color(if !a.leftovers.is_empty() {
                        c.warning
                    } else {
                        c.accent
                    })
                })
                .collect();
            let chart = Chart::new(chart_points)
                .kind(ChartKind::HorizontalBar)
                .value_suffix(" MB")
                .show_values(true)
                .size(avail, 220.0)
                .framed(false)
                .build(arena, t);
            let chart_panel = kit::panel(
                arena,
                t,
                "Heaviest applications",
                "Total bundle + matched leftovers (MB).",
                None,
                chart,
            );

            let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
            let list_panel = kit::panel(
                arena,
                t,
                "Installed applications",
                &format!(
                    "{} matching ({} total) · removing moves app bundle + matched leftovers to Trash",
                    plural(filtered.len() as u64, "app"),
                    apps.len()
                ),
                None,
                list,
            );
            ui!(arena, t => Column(w_full, gap: t.space.md, children: [toolbar, chart_panel, list_panel]))
        }
    }
}
