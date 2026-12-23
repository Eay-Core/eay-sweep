//! AI Organize & Dry-Run ActionPlan view: review Before -> After steps before applying.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::PlanState;
use crate::*;
use eayui_components::{
    AlertBanner, Badge, BadgeTone, Button, ButtonVariant, ChipItem, Chips, ControlSize, IconKind,
    ItemGroup, Status, StatusKind, TextInput, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::action_plan::{ActionOperation, RiskLevel};
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let folder = super::root_label(&app.root);

    let guard_pill = Status::new("SafetyGuard active", StatusKind::Online)
        .pulse(false)
        .build(arena, t);
    let ai_status = match app.worker.ai_health() {
        Some(Ok(msg)) => Status::new(msg, StatusKind::Online)
            .pulse(false)
            .build(arena, t),
        Some(Err(msg)) => Status::new(msg, StatusKind::Offline).build(arena, t),
        None => Status::new("eay-core unchecked", StatusKind::Building)
            .pulse(false)
            .build(arena, t),
    };
    let check_btn = Button::new("Check eay-core")
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::RefreshCw)
        .on_click(msg(ACT_AI_HEALTH_CHECK))
        .build(arena, t);
    let toolbar = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, items_center, children: [
            Button(
                format!("Smart tidy {folder}"),
                variant: ButtonVariant::Primary,
                size: ControlSize::Sm,
                on_click: msg(ACT_PLAN_LOCAL),
            ),
            Button(
                "Ask eay-core AI",
                variant: ButtonVariant::Outline,
                size: ControlSize::Sm,
                on_click: msg(ACT_PLAN_AI),
            ),
            Button(
                "Clear plan",
                variant: ButtonVariant::Ghost,
                size: ControlSize::Sm,
                on_click: msg(ACT_PLAN_CLEAR),
            ),
            guard_pill,
            ai_status,
            check_btn,
        ])
    );

    let prompt_input = TextInput::new(app.ai_prompt.as_str())
        .placeholder("Describe how to organize this folder (Enter to ask eay-core)...")
        .field_id(FIELD_AI_PROMPT)
        .size(ControlSize::Sm)
        .build(arena, t);
    let preset_chips = Chips::new(AI_PRESETS.iter().enumerate().map(|(i, (label, text))| {
        ChipItem::new(*label, app.ai_prompt.trim() == *text)
            .on_click(msg(ACT_AI_PRESET_BASE + i as u64))
    }))
    .build(arena, t);
    let prompt_box = ui!(arena, t =>
        Container(
            w_full,
            p: t.space.md,
            rounded: t.radius.lg,
            bg: c.surface,
            border: (1.0, c.border),
            child: Column(w_full, gap: t.space.sm, children: [
                Text("Custom instruction for eay-core AI", size: t.type_scale.caption, color: c.text_muted),
                prompt_input,
                Row(w_full, gap: t.space.xs, wrap, items_center, children: [
                    Text("Presets:", size: t.type_scale.caption, color: c.text_muted),
                    preset_chips,
                ]),
            ])
        )
    );

    let body = match app.worker.plan_state() {
        PlanState::Idle => kit::empty(
            arena,
            t,
            IconKind::Wand2,
            "Dry-run folder organizer",
            "Draft a structured ActionPlan using Smart Local Rules (offline) or your local eay-core daemon (http://127.0.0.1:20129). Every step is previewed and validated by SafetyGuard before anything moves.",
            Vec::new(),
        ),
        PlanState::Drafting { started, label } => {
            progress(arena, t, format!("{label} for {folder}"), 0, started)
        }
        PlanState::Applying { started } => {
            progress(arena, t, "Executing approved steps".into(), 0, started)
        }
        PlanState::Failed(err) => ui!(arena, t =>
            AlertBanner("Could not draft plan", err, tone: BadgeTone::Warning)
        ),
        PlanState::Ready(plan) => {
            if plan.steps.is_empty() {
                kit::empty(
                    arena,
                    t,
                    IconKind::Check,
                    "Nothing to change",
                    &plan.summary,
                    Vec::new(),
                )
            } else {
                let rows: Vec<NodeId> = plan
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(idx, step)| {
                        let op_label = match step.operation {
                            ActionOperation::Move => "MOVE",
                            ActionOperation::Rename => "RENAME",
                            ActionOperation::Trash => "TRASH",
                            ActionOperation::ArchiveZip => "ARCHIVE",
                        };
                        let op_tone = match step.operation {
                            ActionOperation::Trash => BadgeTone::Warning,
                            _ => BadgeTone::Info,
                        };
                        let risk_label = match step.risk_level {
                            RiskLevel::Safe => "SAFE",
                            RiskLevel::Caution => "CAUTION",
                        };
                        let risk_tone = match step.risk_level {
                            RiskLevel::Safe => BadgeTone::Success,
                            RiskLevel::Caution => BadgeTone::Warning,
                        };
                        let src_name = step
                            .source_path
                            .strip_prefix(&app.root)
                            .unwrap_or(&step.source_path)
                            .display()
                            .to_string();
                        let title = match &step.destination_path {
                            Some(dest) => format!(
                                "{src_name}  ->  {}",
                                dest.parent()
                                    .and_then(|p| p.file_name())
                                    .map(|n| format!("{}/", n.to_string_lossy()))
                                    .unwrap_or_else(|| dest.display().to_string())
                            ),
                            None => src_name,
                        };
                        let included = !app.plan_excluded.contains(&step.step_id);
                        let toggle = ui!(arena, t =>
                            Button(
                                if included { "Skip" } else { "Include" },
                                variant: if included { ButtonVariant::Ghost } else { ButtonVariant::Outline },
                                size: ControlSize::Sm,
                                on_click: msg(ACT_PLAN_STEP_BASE + idx as u64),
                            )
                        );
                        let op_badge = ui!(arena, t => Badge(op_label, tone: op_tone));
                        let risk_badge = ui!(arena, t => Badge(risk_label, tone: risk_tone));
                        let (icon, tint) = icons::file_icon(&step.source_path);
                        let mut row = ListRow::new(icon, &title, &step.reason);
                        row.tint = tint;
                        row.mono = true;
                        row.outline = included;
                        row.trailing = vec![op_badge, risk_badge, toggle];
                        row.build(arena, t)
                    })
                    .collect();

                let active_steps: Vec<_> = plan
                    .steps
                    .iter()
                    .filter(|s| !app.plan_excluded.contains(&s.step_id))
                    .collect();

                let apply = ui!(arena, t =>
                    Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                        Text(
                            format!(
                                "{} selected · est. {} reclaimed",
                                plural(active_steps.len() as u64, "step"),
                                format_bytes(plan.estimated_reclaimed_bytes)
                            ),
                            size: t.type_scale.small,
                            color: c.text_muted,
                        ),
                        if !active_steps.is_empty() {
                            Button(
                                format!("Apply {} step(s)", active_steps.len()),
                                variant: ButtonVariant::Primary,
                                size: ControlSize::Sm,
                                on_click: msg(ACT_PLAN_APPLY),
                            )
                        }
                    ])
                );

                let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
                let panel = kit::panel(arena, t, "Dry-run ActionPlan", &plan.summary, None, list);
                ui!(arena, t => Column(w_full, gap: t.space.md, children: [apply, panel]))
            }
        }
    };

    ui!(arena, t => Column(w_full, gap: t.space.md, children: [toolbar, prompt_box, body]))
}
