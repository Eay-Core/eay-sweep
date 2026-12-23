//! Shared page building blocks on top of eayui components, so every page looks the same.

use eayui_components::{
    Card, Empty, IconKind, Item, ItemActions, ItemContent, ItemMedia, ItemSize, ItemVariant, ui,
};
use eayui_core::{ActionId, EayTheme, NodeId, Rgba, UiArena};

/// A page section: [`Card`] with a title, optional description and optional header action.
pub fn panel(
    arena: &mut UiArena,
    t: &EayTheme,
    title: &str,
    subtitle: &str,
    action: Option<NodeId>,
    body: NodeId,
) -> NodeId {
    panel_card(title, subtitle, action, body).build(arena, t)
}

/// [`panel`] with a fixed width: header text is then measured at the real width
/// (an auto-width card next to another one gets measured narrow and grows too tall).
pub fn panel_w(
    arena: &mut UiArena,
    t: &EayTheme,
    width: f32,
    title: &str,
    subtitle: &str,
    body: NodeId,
) -> NodeId {
    panel_card(title, subtitle, None, body)
        .width(width)
        .build(arena, t)
}

fn panel_card<'a>(
    title: &'a str,
    subtitle: &'a str,
    action: Option<NodeId>,
    body: NodeId,
) -> Card<'a> {
    let mut card = Card::new(title).child(body);
    if !subtitle.is_empty() {
        card = card.subtitle(subtitle);
    }
    if let Some(a) = action {
        card = card.action(a);
    }
    card
}

/// Empty / call-to-action state: icon, title, description and buttons.
pub fn empty(
    arena: &mut UiArena,
    t: &EayTheme,
    icon: IconKind,
    title: &str,
    description: &str,
    actions: Vec<NodeId>,
) -> NodeId {
    Empty::new(title)
        .description(description)
        .icon(icon)
        .actions(actions)
        .build(arena, t)
}

/// One list row: framed icon, single-line title and description, trailing nodes.
pub struct ListRow<'a> {
    pub icon: IconKind,
    pub tint: Option<Rgba>,
    pub title: &'a str,
    pub description: &'a str,
    /// Path-like titles read better in the monospace face.
    pub mono: bool,
    pub trailing: Vec<NodeId>,
    pub on_click: Option<ActionId>,
    pub outline: bool,
}

impl<'a> ListRow<'a> {
    pub fn new(icon: IconKind, title: &'a str, description: &'a str) -> Self {
        Self {
            icon,
            tint: None,
            title,
            description,
            mono: false,
            trailing: Vec::new(),
            on_click: None,
            outline: false,
        }
    }

    pub fn build(self, arena: &mut UiArena, t: &EayTheme) -> NodeId {
        let c = &t.colors;
        let mut media = ItemMedia::icon(self.icon).size(28.0);
        if let Some(tint) = self.tint {
            media = media.tint(tint);
        }
        let media = media.build(arena, t);
        let (title, desc, mono) = (self.title, self.description, self.mono);
        // Own text nodes instead of ItemTitle: single line, clipped, optional mono.
        let lines = ui!(arena, t =>
            Column(w_full, clip, gap: 2.0, children: [
                if mono {
                    Text(title, size: t.type_scale.small, weight: Medium, family: Mono, max_lines: 1)
                } else {
                    Text(title, size: t.type_scale.small, weight: Medium, max_lines: 1)
                }
                if !desc.is_empty() {
                    Text(desc, size: t.type_scale.caption, color: c.text_muted, max_lines: 1)
                }
            ])
        );
        let content = ItemContent::new([lines]).build(arena);
        let mut item = Item::new().size(ItemSize::Sm).media(media).content(content);
        if self.outline {
            item = item.variant(ItemVariant::Outline);
        }
        if !self.trailing.is_empty() {
            item = item.actions(ItemActions::new(self.trailing).build(arena));
        }
        if let Some(a) = self.on_click {
            item = item.on_click(crate::msg(a));
        }
        item.build(arena, t)
    }
}

/// Height at which a `VirtualList` of `rows` shows every row: 4 px between rows, plus its own
/// padding and border.
pub fn list_height(rows: usize, row_h: f32) -> f32 {
    rows as f32 * (row_h + 4.0) + 18.0
}

/// Right-aligned size/amount label for list trailing slots.
pub fn amount(arena: &mut UiArena, t: &EayTheme, text: String) -> NodeId {
    ui!(arena, t => Text(text, size: t.type_scale.small, weight: SemiBold, no_wrap: true))
}
