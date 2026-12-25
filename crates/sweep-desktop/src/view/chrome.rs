//! App chrome: sidebar and top navbar.

use super::*;
use crate::worker::DupState;
use crate::*;

pub(super) fn sidebar(
    app: &SweepApp,
    running: &[PathBuf],
    report: Option<&ScanReport>,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let item = |label: &'static str, page: usize, icon: IconKind| {
        SidebarItem::new(label, app.page == page, msg(ACT_PAGE_BASE + page as u64)).icon(icon)
    };
    let mut junk = item("Junk", PAGE_JUNK, IconKind::Zap);
    if let Some(r) = report
        && !r.junk.is_empty()
    {
        junk = junk.badge(format_bytes(r.junk.iter().map(|j| j.bytes).sum()));
    }
    let mut trash_item = item("Trash", PAGE_TRASH, IconKind::Trash2);
    if let Some(trash) = trash_dir()
        && let RootState::Ready { report, .. } = app.worker.state(&trash)
        && report.unreadable.first() != Some(&trash)
        && report.total_bytes > 0
    {
        trash_item = trash_item.badge(format_bytes(report.total_bytes));
    }
    let mut dupes = item("Duplicates", PAGE_DUPLICATES, IconKind::Copy);
    match app.worker.dup_state(&app.root) {
        DupState::Running { .. } => dupes = dupes.badge("…"),
        DupState::Ready(report) if report.wasted_bytes() > 0 => {
            dupes = dupes.badge(format_bytes(report.wasted_bytes()));
        }
        _ => {}
    }
    let mut locations: Vec<SidebarItem> = app
        .roots
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let item =
                SidebarItem::new(root_label(r), *r == app.root, msg(ACT_ROOT_BASE + i as u64))
                    .icon(IconKind::Folder);
            if running.contains(r) {
                item.badge("…")
            } else {
                item
            }
        })
        .collect();
    // A folder reached by drilling in or the breadcrumb is shown too while it is current.
    if !app.roots.contains(&app.root) && !app.drives.iter().any(|d| d.mount == app.root) {
        let item = SidebarItem::new(
            root_label(&app.root),
            true,
            msg(ACT_PAGE_BASE + PAGE_OVERVIEW as u64),
        )
        .icon(IconKind::Folder);
        locations.push(if running.contains(&app.root) {
            item.badge("…")
        } else {
            item
        });
    }
    locations
        .push(SidebarItem::new("Choose folder…", false, msg(ACT_PICK_FOLDER)).icon(IconKind::Plus));
    let drives: Vec<SidebarItem> = app
        .drives
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let item = SidebarItem::new(
                &d.label,
                d.mount == app.root,
                msg(ACT_DRIVE_BASE + i as u64),
            )
            .icon(IconKind::HardDrive);
            if running.contains(&d.mount) {
                item.badge("…")
            } else {
                item.badge(format!("{} free", format_bytes(d.available)))
            }
        })
        .collect();
    let groups = [
        SidebarGroup::new(
            "Analyze",
            [
                item("Overview", PAGE_OVERVIEW, IconKind::LayoutDashboard),
                item("Storage map", PAGE_MAP, IconKind::PieChart),
                item("Explorer", PAGE_EXPLORER, IconKind::FolderOpen),
                item("Largest files", PAGE_FILES, IconKind::Files),
                item("Processes & Ports", PAGE_SYSTEM, IconKind::Cpu),
            ],
        ),
        SidebarGroup::new(
            "Clean",
            [
                junk,
                dupes,
                item("Git repos", PAGE_REPOS, IconKind::FolderGit),
                item("Dev & AI caches", PAGE_DEV_DEEP, IconKind::Brain),
                item("Clutter", PAGE_CLUTTER, IconKind::Sparkles),
                item("Uninstaller", PAGE_APPS, IconKind::Package),
                trash_item,
                item("History & Undo", PAGE_HISTORY, IconKind::History),
            ],
        ),
        SidebarGroup::new(
            "Automate",
            [
                item("AI Organize", PAGE_ORGANIZE, IconKind::Wand2),
                item("Backup", PAGE_BACKUP, IconKind::CloudUpload),
                item("Rules & MCP", PAGE_RULES, IconKind::Sliders),
                item("Preferences", PAGE_PREFS, IconKind::Settings),
            ],
        ),
        SidebarGroup::new("Drives", drives),
        SidebarGroup::new("Locations", locations),
    ];
    let collapsed = app.sidebar_collapsed;
    let total_jobs = running.len() + app.worker.dup_running() + app.worker.index_running();
    let jobs = match total_jobs {
        0 => "Storage manager".to_string(),
        1 => "1 job running…".to_string(),
        n => format!("{n} jobs running…"),
    };
    let footer_node = if total_jobs > 0 && !collapsed {
        ui!(arena, t =>
            Row(w_full, p: t.space.xs, gap: t.space.xs, items_center, children: [
                Text(format!("{total_jobs} active"), size: t.type_scale.caption, color: c.text_muted),
                Container(grow: 1.0, min_w: 0.0),
                Button("Cancel all", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: msg(ACT_CANCEL_ALL_JOBS)),
            ])
        )
    } else if !collapsed {
        let ver_label = format!("v{}", crate::worker::APP_VERSION);
        let check_label = match app.worker.update_status() {
            sweep_domain::entities::updater::UpdateStatus::Checking => "Checking…",
            sweep_domain::entities::updater::UpdateStatus::Available(_) => "Update!",
            _ => "Updates",
        };
        ui!(arena, t =>
            Row(w_full, p: t.space.xs, gap: t.space.xs, items_center, children: [
                Text(ver_label, size: t.type_scale.caption, color: c.text_muted),
                Container(grow: 1.0, min_w: 0.0),
                Button(check_label, variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_UPDATE_CHECK)),
            ])
        )
    } else {
        ui!(arena, t => Container(p: t.space.xs))
    };
    let logo = Image::memory(BRAND_LOGO_PNG.to_vec())
        .size(30.0, 30.0)
        .shape(ImageShape::Rounded)
        .bordered(false)
        .build(arena, t);
    let sidebar = ui!(arena, t =>
        Sidebar(
            groups,
            id: 0x5357_4545_5001,
            width: SIDEBAR_W,
            collapsed: collapsed,
            header: Row(gap: t.space.sm, items_center, p: t.space.xs, children: [
                logo,
                if !collapsed {
                    Column(children: [
                        Text("eay-sweep", weight: SemiBold),
                        Text(jobs, size: t.type_scale.caption, color: c.text_muted),
                    ])
                }
            ]),
            footer: footer_node,
        )
    );
    // The menu is between the header and the footer. eayui 0.25 cuts it off in a low window.
    let mut parts = std::mem::take(&mut arena.nodes[sidebar].children);
    let menu = parts[1];
    parts[1] = thin_scrollbar(arena, menu, SCROLL_SIDEBAR);
    // The scrollbar goes in the padding of the sidebar, beside the entries.
    let gutter = t.space.sm - 2.0;
    arena.nodes[parts[1]].style.margin.right = -gutter;
    arena.nodes[menu].style.padding.right += gutter;
    // A new node, because layout needs children to be older than their parent.
    let rail = div().children(parts).build(arena);
    arena.nodes[rail].style = arena.nodes[sidebar].style.clone();
    arena.nodes[rail].accessible = arena.nodes[sidebar].accessible.take();
    rail
}

pub(super) fn navbar(
    app: &SweepApp,
    state: &RootState,
    arena: &mut UiArena,
    t: &EayTheme,
) -> NodeId {
    let c = &t.colors;
    let crumbs: Vec<&Path> = app.root.ancestors().collect();
    let last = crumbs.len() - 1;
    let crumbs: Vec<BreadcrumbItem> = crumbs
        .iter()
        .rev()
        .enumerate()
        .map(|(i, p)| {
            if i == last {
                BreadcrumbItem::current(root_label(p))
            } else {
                BreadcrumbItem::link(root_label(p), msg(ACT_CRUMB_BASE + i as u64))
            }
        })
        .collect();
    let action = match state {
        RootState::Scanning { .. }
        | RootState::Ready {
            rescanning: Some(_),
            ..
        } => {
            let info = match state {
                RootState::Ready {
                    rescanning: Some(n),
                    ..
                } => format!("Rescanning… {} entries", fmt_count(*n)),
                _ => String::new(),
            };
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    Text(info, size: t.type_scale.caption, color: c.text_muted),
                    Button("Cancel scan", variant: ButtonVariant::Danger, size: ControlSize::Sm, on_click: msg(ACT_CANCEL_SCAN)),
                ])
            )
        }
        // No spinner: it would redraw the whole window 60 times a second.
        RootState::Cleaning { .. } => ui!(arena, t =>
            Button("Cleaning…", variant: ButtonVariant::Primary, size: ControlSize::Sm, disabled: true)
        ),
        _ => {
            let (label, scanned) = match state {
                RootState::Ready { scanned_at, .. } => ("Rescan", ago(*scanned_at)),
                _ => ("Scan", String::new()),
            };
            let scan_btn = Button::new(label)
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm)
                .leading_icon(IconKind::RefreshCw)
                .on_click(msg(ACT_SCAN))
                .build(arena, t);
            ui!(arena, t =>
                Row(gap: t.space.sm, items_center, children: [
                    if !scanned.is_empty() {
                        Text(scanned, size: t.type_scale.caption, color: c.text_muted, no_wrap: true)
                    }
                    scan_btn,
                ])
            )
        }
    };
    let running = app.worker.running();
    let busy =
        !running.is_empty() || app.worker.dup_running() > 0 || app.worker.index_running() > 0;
    let status_dot = Status::new(
        if busy { "Working" } else { "Ready" },
        if busy {
            StatusKind::Building
        } else {
            StatusKind::Online
        },
    )
    // A pulsing dot would redraw the whole window 60 times a second.
    .pulse(false)
    .build(arena, t);
    let palette_btn = Button::new(if cfg!(target_os = "macos") {
        "Search ⌘K"
    } else {
        "Search Ctrl+K"
    })
    .variant(ButtonVariant::Outline)
    .size(ControlSize::Sm)
    .leading_icon(IconKind::Search)
    .on_click(msg(ACT_PALETTE_OPEN))
    .build(arena, t);
    let toggle_icon = if app.sidebar_collapsed {
        IconKind::PanelLeft
    } else {
        IconKind::PanelLeftClose
    };
    let sidebar_btn = ui!(arena, t =>
        Container(
            w: 30.0,
            h: 30.0,
            rounded: t.radius.md,
            bg: c.canvas,
            border: (1.0, c.border),
            items_center,
            justify_center,
            on_click: msg(ACT_SIDEBAR_TOGGLE),
            child: Icon(toggle_icon, size: 15.0, color: c.text_secondary),
        )
    );
    let theme_btn = ui!(arena, t =>
        Container(
            w: 30.0,
            h: 30.0,
            rounded: t.radius.md,
            bg: c.canvas,
            border: (1.0, c.border),
            items_center,
            justify_center,
            on_click: msg(ACT_THEME_TOGGLE),
            child: Icon(
                if app.dark_mode { IconKind::Sun } else { IconKind::Moon },
                size: 15.0,
                color: c.text_secondary,
            ),
        )
    );
    let divider = ui!(arena, t => Container(w: 1.0, h: 18.0, bg: c.border));
    ui!(arena, t =>
        Container(
            w_full,
            h: 52.0,
            px: t.space.md,
            rounded: t.radius.lg,
            bg: c.surface,
            border: (1.0, c.border),
            child: Row(w_full, h_full, justify_between, items_center, gap: t.space.md, children: [
                Row(min_w: 0.0, grow: 1.0, gap: t.space.sm, items_center, clip, children: [
                    sidebar_btn,
                    divider,
                    Container(grow: 1.0, min_w: 0.0, child: Breadcrumb(crumbs, separator: "›", one_line)),
                ]),
                Row(gap: t.space.sm, items_center, children: [
                    palette_btn,
                    theme_btn,
                    Container(w: 1.0, h: 18.0, bg: c.border),
                    status_dot,
                    action,
                ]),
            ])
        )
    )
}
