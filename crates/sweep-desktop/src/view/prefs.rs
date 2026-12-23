//! Preferences page: notification behavior, toast auto-dismiss timer, updater, and theme.

use super::kit::{self, ListRow};
use crate::prefs::TOAST_DURATION_CHOICES;
use crate::worker::APP_VERSION;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, Icon, IconKind,
    ItemGroup, ToggleGroup, ToggleGroupItem, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let p = &app.prefs;

    let duration_toggle =
        ToggleGroup::new(TOAST_DURATION_CHOICES.iter().enumerate().map(|(i, &secs)| {
            let label = if secs == 0 {
                "Manual".to_string()
            } else {
                format!("{secs}s")
            };
            ToggleGroupItem::new(
                label,
                p.toast_secs == secs,
                msg(ACT_PREF_TOAST_BASE + i as u64),
            )
        }))
        .size(ControlSize::Sm)
        .build(arena, t);

    let notif_body = ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Checkbox(
                if p.notify_on_scan { CheckboxState::Checked } else { CheckboxState::Unchecked },
                label: "Notify when scan completes",
                description: "Shows a summary toast with folder size and file count.",
                anim_id: 9_500_001,
                on_click: msg(ACT_PREF_NOTIFY_SCAN),
            ),
            Checkbox(
                if p.notify_on_clean { CheckboxState::Checked } else { CheckboxState::Unchecked },
                label: "Notify when cleanup completes",
                description: "Confirms items moved to Trash. Partial errors are always shown.",
                anim_id: 9_500_002,
                on_click: msg(ACT_PREF_NOTIFY_CLEAN),
            ),
            Container(w_full, h: 1.0, bg: c.border),
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Column(grow: 1.0, min_w: 180.0, gap: 2.0, children: [
                    Text("Auto-close notifications", size: t.type_scale.small, weight: Medium),
                    Text("Automatically dismiss toast banners after a delay.", size: t.type_scale.caption, color: c.text_muted),
                ]),
                duration_toggle,
            ]),
        ])
    );
    let notif_card = kit::panel(
        arena,
        t,
        "Notifications",
        "Control when toast alerts appear and how long they stay visible.",
        None,
        notif_body,
    );

    let update_body = ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Checkbox(
                if p.auto_check_updates { CheckboxState::Checked } else { CheckboxState::Unchecked },
                label: "Check for updates automatically on launch",
                description: "Quietly checks GitHub Releases in the background when eay-sweep opens.",
                anim_id: 9_500_003,
                on_click: msg(ACT_PREF_AUTO_UPDATE),
            ),
            Container(w_full, h: 1.0, bg: c.border),
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Icon(IconKind::Download, size: 16.0, color: c.accent),
                Column(grow: 1.0, min_w: 160.0, gap: 2.0, children: [
                    Text("Current version", size: t.type_scale.small, weight: Medium),
                    Text("GitHub Releases · SHA-256 verified", size: t.type_scale.caption, color: c.text_muted),
                ]),
                Badge(format!("v{APP_VERSION}"), tone: BadgeTone::Neutral),
                Button("Check for updates", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_CHECK)),
            ]),
            Container(w_full, h: 1.0, bg: c.border),
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Icon(if app.dark_mode { IconKind::Moon } else { IconKind::Sun }, size: 16.0, color: c.text_secondary),
                Column(grow: 1.0, min_w: 160.0, gap: 2.0, children: [
                    Text("Appearance", size: t.type_scale.small, weight: Medium),
                    Text(if app.dark_mode { "Obsidian Dark with subtle ambient gradient" } else { "Alabaster Light with soft ambient gradient" }, size: t.type_scale.caption, color: c.text_muted),
                ]),
                Button(
                    if app.dark_mode { "Switch to Light" } else { "Switch to Dark" },
                    variant: ButtonVariant::Outline,
                    size: ControlSize::Sm,
                    on_click: msg(ACT_THEME_TOGGLE),
                ),
            ]),
        ])
    );
    let update_card = kit::panel(
        arena,
        t,
        "Updates & Appearance",
        "Keep eay-sweep up to date and switch themes anytime.",
        None,
        update_body,
    );

    let excluded = excluded_card(app, arena, t);
    ui!(arena, t => Column(w_full, gap: t.space.md, children: [excluded, notif_card, update_card]))
}

/// Folders that are never scanned or cleaned.
fn excluded_card(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let list = app.worker.exclusions();
    let add = ui!(arena, t =>
        Button("Add folder…", variant: ButtonVariant::Outline, size: ControlSize::Sm, leading_icon: IconKind::Plus, on_click: msg(ACT_EXCLUDE_ADD))
    );
    let body = if list.is_empty() {
        ui!(arena, t =>
            Text("No excluded folders.", size: t.type_scale.small, color: t.colors.text_muted)
        )
    } else {
        let rows: Vec<NodeId> = list
            .folders()
            .iter()
            .take(SLOTS as usize)
            .enumerate()
            .map(|(i, folder)| {
                let remove = ui!(arena, t =>
                    Button("Remove", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_EXCLUDE_REMOVE_BASE + i as u64))
                );
                let path = folder.display().to_string();
                let mut row = ListRow::new(IconKind::EyeOff, &path, "");
                row.trailing = vec![remove];
                row.build(arena, t)
            })
            .collect();
        ItemGroup::new(rows).gap(2.0).build(arena, t)
    };
    kit::panel(
        arena,
        t,
        "Excluded folders",
        "Never scanned, listed or cleaned, also by the MCP server. Their size is missing from totals.",
        Some(add),
        body,
    )
}
