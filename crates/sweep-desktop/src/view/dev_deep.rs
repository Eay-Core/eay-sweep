//! Deep Dev & AI Model Cleaner: Ollama, HuggingFace, LM Studio, Whisper, Torch, Xcode/Simulators, Docker & package caches.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::DeepState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Chart, ChartKind, ChartPoint, ChipItem, Chips,
    ControlSize, IconKind, ItemGroup, ui,
};
use eayui_core::{EayTheme, NodeId, Rgba, UiArena};
use sweep_domain::entities::dev_deep::DeepCategory;
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let mut chip_items =
        vec![ChipItem::new("All", app.deep_cat_filter.is_none()).on_click(msg(ACT_DEEP_CAT_BASE))];
    for (i, cat) in DeepCategory::ALL.iter().enumerate() {
        chip_items.push(
            ChipItem::new(cat.label(), app.deep_cat_filter == Some(*cat))
                .on_click(msg(ACT_DEEP_CAT_BASE + 1 + i as u64)),
        );
    }
    let chips = Chips::new(chip_items).build(arena, t);
    let scan_btn = Button::new("Scan dev caches")
        .variant(ButtonVariant::Outline)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::RefreshCw)
        .on_click(msg(ACT_DEEP_SCAN))
        .build(arena, t);
    let toolbar = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, items_center, children: [
            chips,
            scan_btn,
        ])
    );

    match app.worker.deep_state() {
        DeepState::Idle => {
            let start = ui!(arena, t =>
                Button("Scan AI models & dev caches", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_DEEP_SCAN))
            );
            kit::empty(
                arena,
                t,
                IconKind::Brain,
                "Deep developer & AI model cleaner",
                "Finds Ollama/HuggingFace/LM Studio/Whisper/Torch weights, Xcode DerivedData & CoreSimulator caches, Homebrew/uv/Cargo/pip/npm caches, and Docker build cache.",
                vec![start],
            )
        }
        DeepState::Running { started, label } => progress(arena, t, label.to_string(), 0, started),
        DeepState::Ready(report) => {
            // Docker status card
            let docker_panel = if report.docker_available {
                let prune_btn = ui!(arena, t =>
                    Button(
                        "Prune build cache",
                        variant: ButtonVariant::Outline,
                        size: ControlSize::Sm,
                        on_click: msg(ACT_DEEP_DOCKER_PRUNE_OPEN),
                    )
                );
                let docker_rows: Vec<NodeId> = report
                    .docker_rows
                    .iter()
                    .map(|row| {
                        let desc = format!("Reclaimable: {}", row.reclaimable);
                        let mut r = ListRow::new(IconKind::Docker, &row.kind, &desc);
                        r.tint = Some(Rgba::hex(0x2496ED));
                        r.mono = true;
                        r.trailing = vec![kit::amount(arena, t, row.size.clone())];
                        r.build(arena, t)
                    })
                    .collect();
                let list = ItemGroup::new(docker_rows).gap(4.0).build(arena, t);
                kit::panel(
                    arena,
                    t,
                    "Docker disk usage",
                    "Runs `docker builder prune -f` — volumes and running containers stay untouched.",
                    Some(prune_btn),
                    list,
                )
            } else {
                let note = ui!(arena, t =>
                    Text("Start Docker Desktop or Colima to inspect Docker disk usage.", size: t.type_scale.small, color: c.text_muted)
                );
                kit::panel(
                    arena,
                    t,
                    "Docker",
                    "Docker daemon not detected or not running.",
                    None,
                    note,
                )
            };

            let filtered: Vec<_> = report
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| app.deep_cat_filter.is_none_or(|cat| cat == i.category))
                .collect();

            if filtered.is_empty() {
                return ui!(arena, t =>
                    Column(w_full, gap: t.space.md, children: [
                        toolbar,
                        docker_panel,
                        kit::empty(
                            arena,
                            t,
                            IconKind::Check,
                            "No caches in this category",
                            "Nothing found for the selected filter.",
                            Vec::new(),
                        ),
                    ])
                );
            }

            let avail = (arena.viewport_width
                - super::SIDEBAR_W
                - 2.0 * t.space.sm
                - 2.0 * t.space.lg
                - 32.0)
                .max(280.0);
            let chart_points: Vec<ChartPoint> = filtered
                .iter()
                .take(8)
                .map(|(_, item)| {
                    ChartPoint::new(
                        item.label.as_str(),
                        (item.size_bytes as f64 / 1_048_576.0).round() as f32,
                    )
                    .color(match item.category {
                        DeepCategory::AiModels => c.accent,
                        DeepCategory::XcodeSimulators => c.info,
                        DeepCategory::Docker => c.warning,
                        DeepCategory::PackageCaches => c.success,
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
                "Largest deep caches",
                "Footprint in MB by category.",
                None,
                chart,
            );

            let rows: Vec<NodeId> = filtered
                .iter()
                .map(|(orig_idx, item)| {
                    let selected = app.deep_selected.contains(&item.path);
                    let badge_tone = match item.category {
                        DeepCategory::AiModels => BadgeTone::Warning,
                        DeepCategory::XcodeSimulators => BadgeTone::Info,
                        DeepCategory::Docker => BadgeTone::Neutral,
                        DeepCategory::PackageCaches => BadgeTone::Success,
                    };
                    let cat_badge = ui!(arena, t => Badge(item.category.label(), tone: badge_tone));
                    let sel_btn = ui!(arena, t =>
                        Button(
                            if selected { "Selected" } else { "Select" },
                            variant: if selected { ButtonVariant::Primary } else { ButtonVariant::Outline },
                            size: ControlSize::Sm,
                            on_click: msg(ACT_DEEP_ITEM_BASE + *orig_idx as u64),
                        )
                    );
                    let desc = format!("{} · {}", item.detail, item.path.display());
                    let (icon, tint) = icons::deep_icon(item);
                    let mut row = ListRow::new(icon, &item.label, &desc);
                    row.tint = tint;
                    row.outline = selected;
                    row.trailing = vec![
                        cat_badge,
                        kit::amount(arena, t, format_bytes(item.size_bytes)),
                        sel_btn,
                    ];
                    row.build(arena, t)
                })
                .collect();

            let sel_items = app.selected_deep_items();
            let sel_bytes: u64 = sel_items.iter().map(|i| i.bytes).sum();
            let total_filtered: u64 = filtered.iter().map(|(_, i)| i.size_bytes).sum();
            let action_bar = ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                    Text(
                        format!(
                            "{} totaling {}",
                            plural(filtered.len() as u64, "cache"),
                            format_bytes(total_filtered)
                        ),
                        size: t.type_scale.small,
                        color: c.text_muted,
                    ),
                    if !sel_items.is_empty() {
                        Button(
                            format!("Move {} to Trash ({})", plural(sel_items.len() as u64, "item"), format_bytes(sel_bytes)),
                            variant: ButtonVariant::Primary,
                            size: ControlSize::Sm,
                            on_click: msg(ACT_DEEP_TRASH_OPEN),
                        )
                    }
                ])
            );

            let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
            let list_panel = kit::panel(
                arena,
                t,
                "Deep dev & AI caches",
                "Selected folders move to Trash first and can be restored from History & Undo.",
                None,
                list,
            );

            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    toolbar,
                    docker_panel,
                    action_bar,
                    chart_panel,
                    list_panel,
                ])
            )
        }
    }
}
