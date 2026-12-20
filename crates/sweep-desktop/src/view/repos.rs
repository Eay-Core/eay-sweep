//! Git-Aware Developer Cleaner: finds dormant Git repos and cleans only regenerable build folders.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::ReposState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Chart, ChartKind, ChartPoint, ChipItem, Chips,
    ControlSize, IconKind, ItemGroup, TextInput, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::repo::RepoAgeFilter;
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let folder = super::root_label(&app.root);

    let chips = Chips::new(RepoAgeFilter::ALL.iter().enumerate().map(|(idx, f)| {
        ChipItem::new(f.label(), app.repo_age_filter == *f)
            .on_click(msg(ACT_REPO_FILTER_BASE + idx as u64))
    }))
    .build(arena, t);
    let search = TextInput::new(app.repo_query.as_str())
        .placeholder("Filter repos, branch, or artifact...")
        .field_id(FIELD_REPO_SEARCH)
        .width(260.0)
        .size(ControlSize::Sm)
        .build(arena, t);
    let filters = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, items_center, children: [
            search,
            chips,
            Button(
                "Scan repos",
                variant: ButtonVariant::Outline,
                size: ControlSize::Sm,
                on_click: msg(ACT_REPOS_SCAN),
            )
        ])
    );

    match app.worker.repos_state() {
        ReposState::Idle => {
            let scan_btn = ui!(arena, t =>
                Button(
                    format!("Find Git repos in {folder}"),
                    variant: ButtonVariant::Primary,
                    size: ControlSize::Sm,
                    on_click: msg(ACT_REPOS_SCAN),
                )
            );
            kit::empty(
                arena,
                t,
                IconKind::Folder,
                "Clean dormant project build folders",
                "Detects Git repos and measures target/, node_modules/, .next/, venv/, and other build output. Source code and .git are never touched.",
                vec![scan_btn],
            )
        }
        ReposState::Running { started } => progress(
            arena,
            t,
            format!("Scanning Git repos under {}", app.root.display()),
            0,
            started,
        ),
        ReposState::Ready(repos) => {
            let min_days = app.repo_age_filter.min_days();
            let q = app.repo_query.trim().to_ascii_lowercase();
            let filtered: Vec<_> = repos
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    if r.idle_days < min_days || r.artifacts.is_empty() {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    r.name.to_ascii_lowercase().contains(&q)
                        || r.branch
                            .as_deref()
                            .is_some_and(|b| b.to_ascii_lowercase().contains(&q))
                        || r.artifacts
                            .iter()
                            .any(|a| a.label.to_ascii_lowercase().contains(&q))
                })
                .collect();

            let total_reclaim: u64 = filtered.iter().map(|(_, r)| r.reclaimable_bytes()).sum();
            if filtered.is_empty() {
                return ui!(arena, t =>
                    Column(w_full, gap: t.space.md, children: [
                        filters,
                        kit::empty(
                            arena,
                            t,
                            IconKind::Check,
                            "No matching build artifacts",
                            "Try a wider idle filter or scan your parent Developer/Projects folder.",
                            Vec::new(),
                        ),
                    ])
                );
            }

            let rows: Vec<NodeId> = filtered
                .iter()
                .map(|(orig_idx, repo)| {
                    let branch = repo.branch.as_deref().unwrap_or("detached");
                    let artifact_names: Vec<&str> =
                        repo.artifacts.iter().map(|a| a.label.as_str()).collect();
                    let desc = format!(
                        "{branch} · {} · {}",
                        if repo.idle_days == 0 {
                            "active today".to_string()
                        } else {
                            format!("idle {}d", repo.idle_days)
                        },
                        artifact_names.join(", ")
                    );
                    let selected = app.repo_selected.contains(&repo.path);
                    let badge_tone = if repo.idle_days >= 60 {
                        BadgeTone::Warning
                    } else {
                        BadgeTone::Neutral
                    };
                    let btn = ui!(arena, t =>
                        Button(
                            if selected { "Selected" } else { "Select" },
                            variant: if selected { ButtonVariant::Primary } else { ButtonVariant::Outline },
                            size: ControlSize::Sm,
                            on_click: msg(ACT_REPO_ITEM_BASE + *orig_idx as u64),
                        )
                    );
                    let reveal_btn = Button::new("Reveal")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .leading_icon(IconKind::ExternalLink)
                        .on_click(msg(ACT_REVEAL_REPO_BASE + *orig_idx as u64))
                        .build(arena, t);
                    let age_badge = ui!(arena, t =>
                        Badge(format!("{}d", repo.idle_days), tone: badge_tone)
                    );
                    let (icon, tint) = icons::repo_icon(repo);
                    let mut row = ListRow::new(icon, &repo.name, &desc);
                    row.tint = tint;
                    row.outline = selected;
                    row.trailing = vec![
                        age_badge,
                        kit::amount(arena, t, format_bytes(repo.reclaimable_bytes())),
                        reveal_btn,
                        btn,
                    ];
                    row.build(arena, t)
                })
                .collect();

            let sel_items = app.selected_repo_artifacts();
            let sel_bytes: u64 = sel_items.iter().map(|i| i.bytes).sum();
            let bar = ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                    Text(
                        format!(
                            "{} with {} reclaimable",
                            plural(filtered.len() as u64, "repo"),
                            format_bytes(total_reclaim)
                        ),
                        size: t.type_scale.small,
                        color: c.text_muted,
                    ),
                    Button("Select dormant (30d+)", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_REPO_SELECT_DORMANT)),
                    if !sel_items.is_empty() {
                        Button(
                            format!("Move {} to Trash ({})", plural(sel_items.len() as u64, "folder"), format_bytes(sel_bytes)),
                            variant: ButtonVariant::Primary,
                            size: ControlSize::Sm,
                            on_click: msg(ACT_REPO_TRASH_OPEN),
                        )
                    }
                ])
            );

            let avail = (arena.viewport_width
                - super::SIDEBAR_W
                - 2.0 * t.space.sm
                - 2.0 * t.space.lg
                - 32.0)
                .max(280.0);
            let chart_points: Vec<ChartPoint> = filtered
                .iter()
                .take(8)
                .map(|(_, repo)| {
                    ChartPoint::new(
                        repo.name.as_str(),
                        (repo.reclaimable_bytes() as f64 / 1_048_576.0).round() as f32,
                    )
                    .color(if repo.idle_days >= 60 {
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
                "Largest reclaimable repos",
                "Build artifact footprint (MB). Amber = idle 60d+.",
                None,
                chart,
            );

            let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
            let panel = kit::panel(
                arena,
                t,
                "Git repositories",
                "Only build/dependency folders move to Trash. Source code and .git remain untouched.",
                None,
                list,
            );

            ui!(arena, t => Column(w_full, gap: t.space.md, children: [filters, bar, chart_panel, panel]))
        }
    }
}
