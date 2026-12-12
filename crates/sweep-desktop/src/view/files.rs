use super::kit::{self, ListRow};
use super::{plural, rel};
use eayui_components::{IconKind, ItemGroup};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::scan_report::ScanReport;
use sweep_domain::value_objects::byte_size::format_bytes;

/// The largest individual files under the root, biggest first: name, folder, size.
pub fn view(r: &ScanReport, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    if r.largest_files.is_empty() {
        return kit::empty(
            arena,
            t,
            IconKind::File,
            "No files here",
            "This folder has no files of its own or in its subfolders.",
            Vec::new(),
        );
    }
    let mut rows = Vec::new();
    for f in &r.largest_files {
        let name = f
            .path
            .file_name()
            .map_or_else(|| rel(r, &f.path), |n| n.to_string_lossy().into_owned());
        let folder = f
            .path
            .parent()
            .map(|p| rel(r, p))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| "this folder".into());
        let mut row = ListRow::new(IconKind::File, &name, &folder);
        row.trailing = vec![kit::amount(arena, t, format_bytes(f.bytes))];
        rows.push(row.build(arena, t));
    }
    let list = ItemGroup::new(rows).gap(2.0).build(arena, t);
    let total: u64 = r.largest_files.iter().map(|f| f.bytes).sum();
    kit::panel(
        arena,
        t,
        "Largest files",
        &format!(
            "{} taking {} together",
            plural(r.largest_files.len() as u64, "file"),
            format_bytes(total)
        ),
        None,
        list,
    )
}
