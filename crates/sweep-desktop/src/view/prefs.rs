//! Preferences page: notification behavior, toast auto-dismiss timer, updater, and theme.

use super::backdrop;
use super::kit::{self, ListRow};
use crate::prefs::{Background, GlassBlur, TOAST_DURATION_CHOICES, ThemeChoice};
use crate::worker::APP_VERSION;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize, Icon, IconKind,
    ItemGroup, Slider, ToggleGroup, ToggleGroupItem, ui,
};
use eayui_core::{DecorateNode, EayTheme, FontWeight, NodeId, UiArena};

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
        ])
    );
    let update_card = kit::panel(
        arena,
        t,
        "Updates",
        "New versions come from GitHub Releases.",
        None,
        update_body,
    );

    let theme_toggle = ToggleGroup::new(ThemeChoice::ALL.iter().enumerate().map(|(i, &choice)| {
        ToggleGroupItem::new(
            choice.label(),
            p.theme == choice,
            msg(ACT_THEME_BASE + i as u64),
        )
    }))
    .size(ControlSize::Sm)
    .build(arena, t);
    let swatches: Vec<NodeId> = Background::ALL
        .iter()
        .enumerate()
        .map(|(i, &background)| swatch(app, background, i, arena, t))
        .collect();
    let glass_rows = if p.glass {
        glass_rows(app, arena, t)
    } else {
        Vec::new()
    };
    let appearance_body = ui!(arena, t =>
        Column(w_full, gap: t.space.md, children: [
            Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                Column(grow: 1.0, min_w: 180.0, gap: 2.0, children: [
                    Text("Theme", size: t.type_scale.small, weight: Medium),
                    Text("System follows the light or dark setting of your computer.", size: t.type_scale.caption, color: c.text_muted),
                ]),
                theme_toggle,
            ]),
            Container(w_full, h: 1.0, bg: c.border),
            Text("Background", size: t.type_scale.small, weight: Medium),
            Row(w_full, gap: t.space.md, wrap, children: [
                for s in swatches { s }
            ]),
            Container(w_full, h: 1.0, bg: c.border),
            Checkbox(
                if p.glass { CheckboxState::Checked } else { CheckboxState::Unchecked },
                label: "Glass",
                description: if cfg!(target_os = "macos") {
                    "The desktop shows through the window, blurred. Dialogs stay solid."
                } else {
                    "The background shows through the sidebar, the top bar and the cards. Dialogs stay solid."
                },
                anim_id: 9_500_005,
                on_click: msg(ACT_GLASS_TOGGLE),
            ),
            for row in glass_rows { row }
        ])
    );
    let appearance = kit::panel(arena, t, "Appearance", "", None, appearance_body);
    let excluded = excluded_card(app, arena, t);
    ui!(arena, t => Column(w_full, gap: t.space.md, children: [appearance, excluded, notif_card, update_card]))
}

/// How the glass looks. Only macOS shows the desktop, so the rest has less to set.
fn glass_rows(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> Vec<NodeId> {
    let p = &app.prefs;
    let slider = |value: u8, action, arena: &mut UiArena| {
        Slider::new(f32::from(value), 0.0, 100.0)
            .step(5.0)
            .width(200.0)
            .on_change(msg(action))
            .build(arena, t)
    };
    let mut rows = Vec::new();
    if cfg!(target_os = "macos") {
        let transparency = slider(p.glass_transparency, ACT_GLASS_TRANSPARENCY, arena);
        rows.push((
            "Transparency",
            "How much of the desktop shows. Text stays readable at 100.",
            transparency,
        ));
        let blur = ToggleGroup::new(GlassBlur::ALL.iter().enumerate().map(|(i, &blur)| {
            ToggleGroupItem::new(
                blur.label(),
                p.glass_blur == blur,
                msg(ACT_GLASS_BLUR_BASE + i as u64),
            )
        }))
        .size(ControlSize::Sm)
        .build(arena, t);
        rows.push((
            "Blur",
            "Vivid keeps the colours of the desktop, Frosted turns them almost grey.",
            blur,
        ));
    }
    let shine = slider(p.glass_shine, ACT_GLASS_SHINE, arena);
    rows.push((
        "Edge shine",
        "The light on the edges of the sidebar and the top bar.",
        shine,
    ));
    rows.into_iter()
        .map(|(title, hint, control)| {
            ui!(arena, t =>
                Row(w_full, gap: t.space.sm, items_center, wrap, children: [
                    Column(grow: 1.0, min_w: 180.0, gap: 2.0, children: [
                        Text(title, size: t.type_scale.small, weight: Medium),
                        Text(hint, size: t.type_scale.caption, color: t.colors.text_muted),
                    ]),
                    control,
                ])
            )
        })
        .collect()
}

/// A small version of `background` with its name; a click chooses it.
fn swatch(
    app: &SweepApp,
    background: Background,
    i: usize,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let size = (104.0, 64.0);
    let chosen = app.prefs.background == background;
    let layers = backdrop::layers(background, app.dark_mode, size, t.radius.md, arena);
    let mut picture = ui!(arena, t =>
        Container(w: size.0, h: size.1, rounded: t.radius.md, clip, bg: app.theme.colors.canvas.with_alpha(1.0), border: (1.0, c.border_strong), children: [
            for layer in layers { layer }
        ])
    );
    if chosen {
        picture = picture.with_ring(arena, 2.0, 2.0, c.accent);
    }
    ui!(arena, t =>
        Column(gap: 6.0, items_center, on_click: msg(ACT_BACKGROUND_BASE + i as u64), children: [
            picture,
            Text(
                background.label(),
                size: t.type_scale.caption,
                weight: if chosen { FontWeight::SemiBold } else { FontWeight::Medium },
                color: if chosen { c.text } else { c.text_muted },
            ),
        ])
    )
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
