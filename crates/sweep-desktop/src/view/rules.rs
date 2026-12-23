//! Automation Rules & MCP Server integration page.

use super::kit::{self, ListRow};
use super::plural;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, ChipItem, Chips, ControlSize, IconKind, ItemGroup,
    Status, StatusKind, TextInput, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::rules::RuleAction;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let rules = app.worker.rules();

    // New rule builder card
    let name_input = TextInput::new(app.rule_name.as_str())
        .placeholder("Rule name (optional)")
        .field_id(FIELD_RULE_NAME)
        .width(240.0)
        .size(ControlSize::Sm)
        .build(arena, t);
    let exts_input = TextInput::new(app.rule_exts.as_str())
        .placeholder("Extensions e.g. dmg, pkg, zip")
        .field_id(FIELD_RULE_EXTS)
        .width(240.0)
        .size(ControlSize::Sm)
        .build(arena, t);
    let age_chips = Chips::new(RULE_AGE_CHOICES.iter().enumerate().map(|(i, &d)| {
        ChipItem::new(format!("{d}d+"), app.rule_age_days == d)
            .on_click(msg(ACT_RULE_AGE_BASE + i as u64))
    }))
    .build(arena, t);
    let action_chips = Chips::new([
        ChipItem::new("Move to Trash", app.rule_action == RuleAction::Trash)
            .on_click(msg(ACT_RULE_ACTION_BASE)),
        ChipItem::new(
            "Group by category",
            app.rule_action == RuleAction::ArchiveCategory,
        )
        .on_click(msg(ACT_RULE_ACTION_BASE + 1)),
    ])
    .build(arena, t);
    let add_btn = Button::new("Add rule")
        .variant(ButtonVariant::Primary)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::Plus)
        .on_click(msg(ACT_RULE_ADD))
        .build(arena, t);
    let builder_body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            Row(w_full, gap: t.space.sm, wrap, items_center, children: [
                name_input,
                exts_input,
                add_btn,
            ]),
            Row(w_full, gap: t.space.sm, wrap, items_center, children: [
                Text("Age:", size: t.type_scale.caption, color: c.text_muted),
                age_chips,
                Text("Action:", size: t.type_scale.caption, color: c.text_muted),
                action_chips,
            ]),
            Text(
                format!("Target folder: {}", app.root.display()),
                size: t.type_scale.caption,
                family: Mono,
                color: c.text_muted,
            ),
        ])
    );
    let builder_panel = kit::panel(
        arena,
        t,
        "New rule",
        "Create a reusable rule targeting the currently selected folder. Rules never auto-delete disk files.",
        None,
        builder_body,
    );

    let rows: Vec<NodeId> = rules
        .iter()
        .enumerate()
        .map(|(i, rule)| {
            let exts = if rule.extensions.is_empty() {
                "all files".to_string()
            } else {
                rule.extensions.join(", ")
            };
            let action_text = match rule.action {
                RuleAction::Trash => "Move to Trash",
                RuleAction::ArchiveCategory => "Group by category",
            };
            let desc = format!(
                "{} · {exts} · >{}d · {action_text}",
                rule.folder.display(),
                rule.older_than_days
            );
            let status_badge = ui!(arena, t =>
                Badge(
                    if rule.enabled { "Enabled" } else { "Paused" },
                    tone: if rule.enabled { BadgeTone::Success } else { BadgeTone::Neutral },
                )
            );
            let toggle = ui!(arena, t =>
                Button(
                    if rule.enabled { "Pause" } else { "Enable" },
                    variant: ButtonVariant::Outline,
                    size: ControlSize::Sm,
                    on_click: msg(ACT_RULE_TOGGLE_BASE + i as u64),
                )
            );
            let del_btn = Button::new("Delete")
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .leading_icon(IconKind::Trash2)
                .on_click(msg(ACT_RULE_DELETE_BASE + i as u64))
                .build(arena, t);
            let mut row = ListRow::new(IconKind::Sliders, &rule.name, &desc);
            row.outline = rule.enabled;
            row.trailing = vec![status_badge, toggle, del_btn];
            row.build(arena, t)
        })
        .collect();

    let auto_badge = match (app.prefs.rule_auto_check, app.worker.auto_rule_matches()) {
        (true, Some(n)) => ui!(arena, t =>
            Badge(format!("Dry-run: {}", plural(n as u64, "match")), tone: if n > 0 { BadgeTone::Warning } else { BadgeTone::Success })
        ),
        (true, None) => Status::new("Auto-check active", StatusKind::Online)
            .pulse(false)
            .build(arena, t),
        (false, _) => ui!(arena, t => Badge("Auto-check off", tone: BadgeTone::Neutral)),
    };
    let auto_toggle = ui!(arena, t =>
        Button(
            if app.prefs.rule_auto_check { "Stop auto-check" } else { "Auto-check (5m)" },
            variant: ButtonVariant::Outline,
            size: ControlSize::Sm,
            on_click: msg(ACT_RULE_AUTO_TOGGLE),
        )
    );
    let preview_btn = ui!(arena, t =>
        Button(
            "Preview matched items",
            variant: ButtonVariant::Primary,
            size: ControlSize::Sm,
            on_click: msg(ACT_RULES_PREVIEW),
        )
    );
    let header_actions = ui!(arena, t =>
        Row(gap: t.space.xs, items_center, wrap, children: [auto_badge, auto_toggle, preview_btn])
    );
    let list = ItemGroup::new(rows).gap(6.0).build(arena, t);
    let rules_panel = kit::panel(
        arena,
        t,
        "Saved cleanup rules",
        "Auto-check runs read-only dry runs every 5 minutes (remembered across launches) and shows a notification when new files match. It never modifies disk. Preview opens steps in AI Organize.",
        Some(header_actions),
        list,
    );

    let mcp_body = ui!(arena, t =>
        Column(w_full, gap: t.space.xs, children: [
            Text(
                "Expose read-only scan, junk, duplicate, repo, app, system process, deep dev cache, clutter, and ActionPlan validation tools over stdio MCP to eay-core and eay-workspace.",
                size: t.type_scale.small,
                color: c.text_muted,
            ),
            Text(
                "Binary: eay-sweep-mcp (stdio JSON-RPC 2.0)",
                size: t.type_scale.caption,
                family: Mono,
                color: c.text,
            ),
            Text(
                "Tools (10): sweep_scan_summary, sweep_find_junk, sweep_find_duplicates, sweep_inspect_metadata, sweep_find_stale_repos, sweep_list_apps, sweep_propose_action_plan, sweep_system_processes, sweep_find_deep_dev, sweep_find_clutter",
                size: t.type_scale.caption,
                family: Mono,
                color: c.text_muted,
            ),
        ])
    );
    let mcp_panel = kit::panel(
        arena,
        t,
        "MCP Server (eay-core / eay-workspace)",
        "Add `eay-sweep-mcp` as a local stdio MCP server.",
        None,
        mcp_body,
    );

    ui!(arena, t => Column(w_full, gap: t.space.md, children: [builder_panel, rules_panel, mcp_panel]))
}
