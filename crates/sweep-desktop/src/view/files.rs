use super::{card, rel};
use eayui_components::ui;
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

/// The largest individual files under the root, biggest first.
pub fn view(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let list = ui!(arena, t =>
        Column(w_full, gap: 2.0, children: [
            for (i, f) in r.largest_files.iter().enumerate() {
                Row(w_full, items_center, gap: t.space.md, p: t.space.xs, rounded: t.radius.md, hover_bg: c.hover, children: [
                    Container(w: 28.0, child: Text(format!("{}", i + 1), size: t.type_scale.small, color: c.text_muted)),
                    Container(grow: 1.0, child: Text(rel(r, &f.path), size: t.type_scale.small, family: Mono, no_wrap: true)),
                    Text(format_bytes(f.bytes), size: t.type_scale.small, weight: SemiBold),
                ])
            }
        ])
    );
    card(arena, t, "Largest files", list)
}
