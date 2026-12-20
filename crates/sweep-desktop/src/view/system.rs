//! Dev Memory & Port Inspector: radial RAM/Swap/CPU rings, top memory processes, and listening TCP ports.

use super::icons;
use super::kit::{self, ListRow};
use super::{plural, progress};
use crate::worker::SystemState;
use crate::*;
use eayui_components::{
    Badge, BadgeTone, Button, ButtonVariant, Chart, ChartKind, ChartPoint, ChipItem, Chips,
    CircularProgress, CircularProgressStyle, ControlSize, IconKind, ItemGroup, RollingNumber,
    TextInput, ui,
};
use eayui_core::{EayTheme, FontWeight, NodeId, UiArena};
use sweep_domain::value_objects::byte_size::format_bytes;

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let search = TextInput::new(app.sys_search.as_str())
        .placeholder("Filter processes or command...")
        .field_id(FIELD_SYS_SEARCH)
        .width(260.0)
        .size(ControlSize::Sm)
        .build(arena, t);
    let dev_chip = Chips::new([
        ChipItem::new("Dev stack only", app.sys_dev_only).on_click(msg(ACT_SYS_DEV_ONLY))
    ])
    .build(arena, t);
    let refresh_btn = Button::new("Refresh")
        .variant(ButtonVariant::Outline)
        .size(ControlSize::Sm)
        .leading_icon(IconKind::RefreshCw)
        .on_click(msg(ACT_SYS_REFRESH))
        .build(arena, t);
    let toolbar = ui!(arena, t =>
        Row(w_full, gap: t.space.sm, wrap, items_center, children: [
            search,
            dev_chip,
            refresh_btn,
        ])
    );

    match app.worker.system_state() {
        SystemState::Idle => {
            let start_btn = ui!(arena, t =>
                Button("Inspect memory & ports", variant: ButtonVariant::Primary, size: ControlSize::Sm, on_click: msg(ACT_SYS_REFRESH))
            );
            kit::empty(
                arena,
                t,
                IconKind::Cpu,
                "Inspect RAM, processes & dev ports",
                "Shows live memory/swap/CPU pressure, top memory-consuming processes (highlighting your dev stack), and listening TCP ports. Protected OS processes cannot be terminated.",
                vec![start_btn],
            )
        }
        SystemState::Running { started } => progress(
            arena,
            t,
            "Sampling memory, processes & ports".into(),
            0,
            started,
        ),
        SystemState::Ready { snapshot, ports } => {
            let ram_pct = if snapshot.total_bytes > 0 {
                (snapshot.used_bytes as f32 / snapshot.total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let swap_pct = if snapshot.swap_total_bytes > 0 {
                (snapshot.swap_used_bytes as f32 / snapshot.swap_total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cpu_pct = (snapshot.cpu_usage_pct / 100.0).clamp(0.0, 1.0);

            let ram_ring = CircularProgress::new(ram_pct)
                .size(64.0)
                .show_label(true)
                .style(CircularProgressStyle {
                    fill: Some(if ram_pct > 0.85 { c.warning } else { c.accent }),
                    track: Some(c.border),
                })
                .build(arena, t);
            let swap_ring = CircularProgress::new(swap_pct)
                .size(64.0)
                .show_label(true)
                .style(CircularProgressStyle {
                    fill: Some(if swap_pct > 0.7 { c.warning } else { c.info }),
                    track: Some(c.border),
                })
                .build(arena, t);
            let cpu_ring = CircularProgress::new(cpu_pct)
                .size(64.0)
                .show_label(true)
                .style(CircularProgressStyle {
                    fill: Some(if cpu_pct > 0.85 { c.warning } else { c.success }),
                    track: Some(c.border),
                })
                .build(arena, t);

            let ram_used_gb =
                RollingNumber::new(0x5150_0001, snapshot.used_bytes as f64 / 1_073_741_824.0)
                    .size(22.0)
                    .weight(FontWeight::Bold)
                    .decimals(1)
                    .suffix(" GB")
                    .build(arena, t);
            let swap_used_gb = RollingNumber::new(
                0x5150_0002,
                snapshot.swap_used_bytes as f64 / 1_073_741_824.0,
            )
            .size(22.0)
            .weight(FontWeight::Bold)
            .decimals(1)
            .suffix(" GB")
            .build(arena, t);
            let port_count_num = RollingNumber::new(0x5150_0003, ports.len() as f64)
                .size(22.0)
                .weight(FontWeight::Bold)
                .build(arena, t);

            let gauges = ui!(arena, t =>
                Row(w_full, gap: t.space.md, wrap, children: [
                    Container(grow: 1.0, min_w: 220.0, p: t.space.md, rounded: t.radius.lg, bg: c.surface, border: (1.0, c.border), child: Row(gap: t.space.md, items_center, children: [
                        ram_ring,
                        Column(gap: 2.0, children: [
                            Text("RAM used", size: t.type_scale.caption, color: c.text_muted),
                            ram_used_gb,
                            Text(format!("of {} total · {} free", format_bytes(snapshot.total_bytes), format_bytes(snapshot.free_bytes)), size: t.type_scale.caption, color: c.text_secondary),
                        ]),
                    ])),
                    Container(grow: 1.0, min_w: 220.0, p: t.space.md, rounded: t.radius.lg, bg: c.surface, border: (1.0, c.border), child: Row(gap: t.space.md, items_center, children: [
                        swap_ring,
                        Column(gap: 2.0, children: [
                            Text("Swap used", size: t.type_scale.caption, color: c.text_muted),
                            swap_used_gb,
                            Text(if snapshot.swap_total_bytes == 0 { "No swap allocated".to_string() } else { format!("of {} swap", format_bytes(snapshot.swap_total_bytes)) }, size: t.type_scale.caption, color: c.text_secondary),
                        ]),
                    ])),
                    Container(grow: 1.0, min_w: 220.0, p: t.space.md, rounded: t.radius.lg, bg: c.surface, border: (1.0, c.border), child: Row(gap: t.space.md, items_center, children: [
                        cpu_ring,
                        Column(gap: 2.0, children: [
                            Text("CPU & ports", size: t.type_scale.caption, color: c.text_muted),
                            port_count_num,
                            Text("listening TCP ports", size: t.type_scale.caption, color: c.text_secondary),
                        ]),
                    ])),
                ])
            );

            // Listening dev ports panel
            let ports_panel = if ports.is_empty() {
                let note = ui!(arena, t =>
                    Text("Nothing listening right now.", size: t.type_scale.small, color: c.text_muted)
                );
                kit::panel(
                    arena,
                    t,
                    "Listening TCP ports",
                    "No listening TCP sockets reported.",
                    None,
                    note,
                )
            } else {
                let port_rows: Vec<NodeId> = ports
                    .iter()
                    .take(20)
                    .map(|p| {
                        let title = format!(":{}  ·  {}", p.port, p.process_name);
                        let desc = format!("PID {} · {}", p.pid, p.address);
                        let port_badge = ui!(arena, t => Badge(format!("TCP {}", p.port), tone: BadgeTone::Info));
                        let mut row = ListRow::new(IconKind::Server, &title, &desc);
                        row.mono = true;
                        row.trailing = vec![port_badge];
                        row.build(arena, t)
                    })
                    .collect();
                let list = ItemGroup::new(port_rows).gap(4.0).build(arena, t);
                kit::panel(
                    arena,
                    t,
                    "Listening TCP ports",
                    &format!("{} active socket(s) (showing up to 20).", ports.len()),
                    None,
                    list,
                )
            };

            let q = app.sys_search.trim().to_ascii_lowercase();
            let filtered: Vec<_> = snapshot
                .processes
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    if app.sys_dev_only && !p.is_dev {
                        return false;
                    }
                    if q.is_empty() {
                        return true;
                    }
                    p.name.to_ascii_lowercase().contains(&q)
                        || p.command.to_ascii_lowercase().contains(&q)
                })
                .collect();

            let avail = (arena.viewport_width
                - super::SIDEBAR_W
                - 2.0 * t.space.sm
                - 2.0 * t.space.lg
                - 32.0)
                .max(280.0);
            let chart_points: Vec<ChartPoint> = filtered
                .iter()
                .take(8)
                .map(|(_, p)| {
                    ChartPoint::new(
                        p.name.as_str(),
                        (p.memory_bytes as f64 / 1_048_576.0).round() as f32,
                    )
                    .color(if p.is_dev { c.accent } else { c.info })
                })
                .collect();
            let chart_panel = if chart_points.is_empty() {
                None
            } else {
                let chart = Chart::new(chart_points)
                    .kind(ChartKind::HorizontalBar)
                    .value_suffix(" MB")
                    .show_values(true)
                    .size(avail, 220.0)
                    .framed(false)
                    .build(arena, t);
                Some(kit::panel(
                    arena,
                    t,
                    "Top memory processes",
                    "RSS footprint (MB). Amber = dev stack process.",
                    None,
                    chart,
                ))
            };

            let proc_rows: Vec<NodeId> = filtered
                .iter()
                .map(|(orig_idx, p)| {
                    let cmd_preview = if p.command.is_empty() {
                        format!("PID {}", p.pid)
                    } else {
                        let clipped: String = p.command.chars().take(90).collect();
                        format!("PID {} · {clipped}", p.pid)
                    };
                    let mut trailing = Vec::new();
                    if p.is_dev {
                        trailing.push(ui!(arena, t => Badge("dev", tone: BadgeTone::Info)));
                    }
                    if p.protected {
                        trailing.push(ui!(arena, t => Badge("system", tone: BadgeTone::Neutral)));
                    }
                    trailing.push(kit::amount(arena, t, format_bytes(p.memory_bytes)));
                    let quit_btn = ui!(arena, t =>
                        Button(
                            "Quit",
                            variant: ButtonVariant::Outline,
                            size: ControlSize::Sm,
                            disabled: p.protected,
                            on_click: msg(ACT_SYS_KILL_BASE + *orig_idx as u64),
                        )
                    );
                    trailing.push(quit_btn);
                    let (icon, tint) = icons::process_icon(&p.name, &p.command);
                    let mut row = ListRow::new(icon, &p.name, &cmd_preview);
                    row.tint = tint;
                    row.mono = true;
                    row.trailing = trailing;
                    row.build(arena, t)
                })
                .collect();
            let proc_list = ItemGroup::new(proc_rows).gap(4.0).build(arena, t);
            let proc_panel = kit::panel(
                arena,
                t,
                "Processes",
                &format!(
                    "{} matching · sends SIGTERM after confirmation",
                    plural(filtered.len() as u64, "process")
                ),
                None,
                proc_list,
            );

            ui!(arena, t =>
                Column(w_full, gap: t.space.md, children: [
                    toolbar,
                    gauges,
                    ports_panel,
                    if let Some(cp) = chart_panel { cp }
                    proc_panel,
                ])
            )
        }
    }
}
