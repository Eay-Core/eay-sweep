//! Cloud & external backup page: configure targets (Local/Drive, S3-compatible, WebDAV, rclone),
//! run verified backups or verify-before-trash offloads, and restore from backup history.

use super::kit::{self, ListRow};
use super::plural;
use crate::worker::BackupJobState;
use crate::*;
use eayui_components::{
    AlertBanner, Badge, BadgeTone, Button, ButtonVariant, Checkbox, CheckboxState, ControlSize,
    IconKind, ItemGroup, TextInput, ToggleGroup, ToggleGroupItem, ui,
};
use eayui_core::{EayTheme, NodeId, UiArena};
use sweep_domain::entities::backup::BackupMode;
use sweep_domain::value_objects::byte_size::format_bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetFormKind {
    #[default]
    Local,
    S3,
    WebDav,
    Rclone,
}

impl TargetFormKind {
    pub const ALL: [Self; 4] = [Self::Local, Self::S3, Self::WebDav, Self::Rclone];

    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local / Drive",
            Self::S3 => "S3-Compatible",
            Self::WebDav => "WebDAV",
            Self::Rclone => "rclone",
        }
    }
}

pub fn view(app: &SweepApp, arena: &mut UiArena, t: &EayTheme) -> NodeId {
    let c = &t.colors;
    let targets = app.worker.backup_targets();
    let history = app.worker.backup_history();
    let state = app.worker.backup_state();

    let status_banner = match state {
        BackupJobState::Idle => None,
        BackupJobState::Running(ref msg) => Some(ui!(arena, t =>
            AlertBanner("Backup in progress", msg.clone(), tone: BadgeTone::Info)
        )),
        BackupJobState::Testing(ref k) => Some(ui!(arena, t =>
            AlertBanner("Testing target…", format!("Checking connectivity to {k}"), tone: BadgeTone::Info)
        )),
        BackupJobState::TestResult(Ok(ref msg)) => Some(ui!(arena, t =>
            AlertBanner("Target connected", msg.clone(), tone: BadgeTone::Success)
        )),
        BackupJobState::TestResult(Err(ref msg)) => Some(ui!(arena, t =>
            AlertBanner("Connection failed", msg.clone(), tone: BadgeTone::Warning)
        )),
        BackupJobState::Done(ref msg) => Some(ui!(arena, t =>
            AlertBanner("Backup complete", msg.clone(), tone: BadgeTone::Success)
        )),
        BackupJobState::Failed(ref msg) => Some(ui!(arena, t =>
            AlertBanner("Backup failed", msg.clone(), tone: BadgeTone::Danger)
        )),
    };

    // Quick options card
    let mode_toggle = ToggleGroup::new([
        ToggleGroupItem::new(
            BackupMode::Copy.label(),
            app.backup_mode == BackupMode::Copy,
            msg(ACT_BACKUP_MODE_COPY),
        ),
        ToggleGroupItem::new(
            BackupMode::Offload.label(),
            app.backup_mode == BackupMode::Offload,
            msg(ACT_BACKUP_MODE_OFFLOAD),
        ),
    ])
    .size(ControlSize::Sm)
    .build(arena, t);
    let no_target = app.backup_active_target.is_none();
    let options_body = ui!(arena, t =>
        Row(w_full, gap: t.space.md, items_center, wrap, children: [
            mode_toggle,
            Checkbox(
                if app.backup_compress { CheckboxState::Checked } else { CheckboxState::Unchecked },
                label: "Compress as .tar.gz before upload",
                description: "Bundles folders into a single verified archive.",
                anim_id: 9_600_001,
                on_click: msg(ACT_BACKUP_COMPRESS_TOGGLE),
            ),
            Container(grow: 1.0, min_w: 0.0),
            Button(
                format!("Backup {}", super::root_label(&app.root)),
                variant: ButtonVariant::Primary,
                size: ControlSize::Sm,
                leading_icon: IconKind::CloudUpload,
                disabled: no_target,
                on_click: msg(ACT_BACKUP_RUN_ROOT),
            ),
        ])
    );
    let options_body = if no_target {
        ui!(arena, t => Column(w_full, gap: t.space.xs, children: [
            options_body,
            Text("Add a backup target first (Set up backup storage), then pick it with Use.", size: t.type_scale.caption, color: c.warning),
        ]))
    } else {
        options_body
    };
    let options_card = kit::panel(
        arena,
        t,
        "Backup & Offload Options",
        "Offload only moves the local source to Trash after upload & checksum verification succeed.",
        None,
        options_body,
    );

    // Saved targets card
    let targets_body = if targets.is_empty() {
        kit::empty(
            arena,
            t,
            IconKind::HardDrive,
            "No backup targets yet",
            "Add an external drive, mounted Google Drive/iCloud folder, S3/R2/MinIO bucket, WebDAV server, or rclone remote below.",
            Vec::new(),
        )
    } else {
        let rows: Vec<NodeId> = targets
            .iter()
            .enumerate()
            .map(|(i, cfg)| {
                let selected = app.backup_active_target == Some(cfg.id);
                let summary = cfg.target.summary();
                let mut row = ListRow::new(IconKind::Cloud, &cfg.name, &summary);
                row.outline = selected;
                let badge = ui!(arena, t =>
                    Badge(cfg.target.kind_label(), tone: if selected { BadgeTone::Info } else { BadgeTone::Neutral })
                );
                let select_btn = ui!(arena, t =>
                    Button(
                        if selected { "Active" } else { "Use" },
                        variant: if selected { ButtonVariant::Primary } else { ButtonVariant::Outline },
                        size: ControlSize::Sm,
                        on_click: msg(ACT_BACKUP_SELECT_BASE + i as u64),
                    )
                );
                let test_btn = ui!(arena, t =>
                    Button("Test", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_BACKUP_TEST_BASE + i as u64))
                );
                let del_btn = ui!(arena, t =>
                    Button("Delete", variant: ButtonVariant::Ghost, size: ControlSize::Sm, on_click: msg(ACT_BACKUP_DELETE_BASE + i as u64))
                );
                row.trailing = vec![badge, select_btn, test_btn, del_btn];
                row.build(arena, t)
            })
            .collect();
        ItemGroup::new(rows).gap(6.0).build(arena, t)
    };
    let targets_card = kit::panel(
        arena,
        t,
        "Saved Targets",
        &plural(targets.len() as u64, "destination"),
        None,
        targets_body,
    );

    // Add target form
    let kind_toggle = ToggleGroup::new(TargetFormKind::ALL.iter().enumerate().map(|(i, &k)| {
        ToggleGroupItem::new(
            k.label(),
            app.backup_form_kind == k,
            msg(ACT_BACKUP_KIND_BASE + i as u64),
        )
    }))
    .size(ControlSize::Sm)
    .build(arena, t);

    let name_in = TextInput::new(app.backup_name.as_str())
        .placeholder("Target name (e.g. Cloudflare R2, External SSD)")
        .field_id(FIELD_BACKUP_NAME)
        .size(ControlSize::Sm)
        .build(arena, t);

    let fields = match app.backup_form_kind {
        TargetFormKind::Local => {
            let browse = ui!(arena, t =>
                Button("Choose folder…", variant: ButtonVariant::Outline, size: ControlSize::Sm,
                    leading_icon: IconKind::FolderOpen, on_click: msg(ACT_BACKUP_PICK_LOCAL))
            );
            let p_in = TextInput::new(app.backup_local_path.as_str())
                .placeholder(
                    "Folder path (e.g. /Volumes/Backup or ~/Library/CloudStorage/GoogleDrive-...)",
                )
                .field_id(FIELD_BACKUP_LOCAL_PATH)
                .size(ControlSize::Sm)
                .build(arena, t);
            ui!(arena, t => Column(w_full, gap: t.space.xs, children: [
                name_in,
                Row(w_full, gap: t.space.xs, items_center, children: [
                    Container(grow: 1.0, basis: 0.0, min_w: 0.0, child: p_in),
                    browse,
                ]),
                Text("External SSD, NAS share, or a synced cloud folder (Google Drive, iCloud, OneDrive, Dropbox).", size: t.type_scale.caption, color: c.text_muted),
            ]))
        }
        TargetFormKind::S3 => {
            let ep = TextInput::new(app.backup_s3_endpoint.as_str())
                .placeholder("Endpoint (e.g. https://<account>.r2.cloudflarestorage.com or https://s3.amazonaws.com)")
                .field_id(FIELD_BACKUP_S3_ENDPOINT)
                .size(ControlSize::Sm)
                .build(arena, t);
            let reg = TextInput::new(app.backup_s3_region.as_str())
                .placeholder("Region (e.g. auto, us-east-1, ap-southeast-1)")
                .field_id(FIELD_BACKUP_S3_REGION)
                .size(ControlSize::Sm)
                .build(arena, t);
            let bucket = TextInput::new(app.backup_s3_bucket.as_str())
                .placeholder("Bucket name")
                .field_id(FIELD_BACKUP_S3_BUCKET)
                .size(ControlSize::Sm)
                .build(arena, t);
            let prefix = TextInput::new(app.backup_s3_prefix.as_str())
                .placeholder("Prefix / folder (optional, e.g. backups/mac)")
                .field_id(FIELD_BACKUP_S3_PREFIX)
                .size(ControlSize::Sm)
                .build(arena, t);
            let ak = TextInput::new(app.backup_s3_access_key.as_str())
                .placeholder("Access Key ID")
                .field_id(FIELD_BACKUP_S3_ACCESS_KEY)
                .size(ControlSize::Sm)
                .build(arena, t);
            let sk = TextInput::new(app.backup_s3_secret_key.as_str())
                .placeholder("Secret Access Key")
                .password(true)
                .field_id(FIELD_BACKUP_S3_SECRET_KEY)
                .size(ControlSize::Sm)
                .build(arena, t);
            ui!(arena, t => Column(w_full, gap: t.space.xs, children: [
                name_in,
                ep,
                Row(w_full, gap: t.space.xs, children: [
                    Container(grow: 1.0, basis: 0.0, child: bucket),
                    Container(grow: 1.0, basis: 0.0, child: reg),
                    Container(grow: 1.0, basis: 0.0, child: prefix),
                ]),
                Row(w_full, gap: t.space.xs, children: [
                    Container(grow: 1.0, basis: 0.0, child: ak),
                    Container(grow: 1.0, basis: 0.0, child: sk),
                ]),
            ]))
        }
        TargetFormKind::WebDav => {
            let url = TextInput::new(app.backup_dav_url.as_str())
                .placeholder(
                    "WebDAV URL (e.g. https://cloud.example.com/remote.php/dav/files/user)",
                )
                .field_id(FIELD_BACKUP_DAV_URL)
                .size(ControlSize::Sm)
                .build(arena, t);
            let user = TextInput::new(app.backup_dav_user.as_str())
                .placeholder("Username")
                .field_id(FIELD_BACKUP_DAV_USER)
                .size(ControlSize::Sm)
                .build(arena, t);
            let pass = TextInput::new(app.backup_dav_pass.as_str())
                .placeholder("Password / App password")
                .password(true)
                .field_id(FIELD_BACKUP_DAV_PASS)
                .size(ControlSize::Sm)
                .build(arena, t);
            ui!(arena, t => Column(w_full, gap: t.space.xs, children: [
                name_in,
                url,
                Row(w_full, gap: t.space.xs, children: [
                    Container(grow: 1.0, basis: 0.0, child: user),
                    Container(grow: 1.0, basis: 0.0, child: pass),
                ]),
            ]))
        }
        TargetFormKind::Rclone => {
            let remotes = app.worker.rclone_remotes();
            let hint = if remotes.is_empty() {
                "rclone not detected or no remotes configured. Install rclone to unlock Google Drive, Dropbox, OneDrive, SFTP & 40+ providers.".to_string()
            } else {
                format!("Detected remotes: {}", remotes.join(", "))
            };
            let rem = TextInput::new(app.backup_rclone_remote.as_str())
                .placeholder("Remote name (e.g. gdrive)")
                .field_id(FIELD_BACKUP_RCLONE_REMOTE)
                .size(ControlSize::Sm)
                .build(arena, t);
            let path = TextInput::new(app.backup_rclone_path.as_str())
                .placeholder("Remote folder path (e.g. Backups/eay-sweep)")
                .field_id(FIELD_BACKUP_RCLONE_PATH)
                .size(ControlSize::Sm)
                .build(arena, t);
            ui!(arena, t => Column(w_full, gap: t.space.xs, children: [
                name_in,
                Row(w_full, gap: t.space.xs, children: [
                    Container(grow: 1.0, basis: 0.0, child: rem),
                    Container(grow: 1.0, basis: 0.0, child: path),
                ]),
                Text(hint, size: t.type_scale.caption, color: c.text_muted),
            ]))
        }
    };

    let form_body = ui!(arena, t =>
        Column(w_full, gap: t.space.sm, children: [
            kind_toggle,
            fields,
            Row(w_full, gap: t.space.xs, children: [
                Button("Add target", variant: ButtonVariant::Primary, size: ControlSize::Sm, leading_icon: IconKind::Plus, on_click: msg(ACT_BACKUP_ADD_TARGET)),
            ]),
        ])
    );
    let form_card = kit::panel(
        arena,
        t,
        if targets.is_empty() {
            "Set up backup storage"
        } else {
            "Add Backup Target"
        },
        "Connect any external drive, S3-compatible bucket, WebDAV server, or rclone remote.",
        None,
        form_body,
    );

    // History card
    let history_body = if history.is_empty() {
        kit::empty(
            arena,
            t,
            IconKind::History,
            "No backups yet",
            "Completed backups and offloads appear here with their BLAKE3 checksum.",
            Vec::new(),
        )
    } else {
        let rows: Vec<NodeId> = history
            .iter()
            .take(40)
            .enumerate()
            .map(|(i, rec)| {
                let name = rec
                    .source_path
                    .file_name()
                    .map_or_else(|| rec.source_path.display().to_string(), |n| n.to_string_lossy().into_owned());
                let desc = format!(
                    "{} ({}) · {} · #{}",
                    rec.target_name,
                    rec.target_kind,
                    format_bytes(rec.bytes),
                    rec.short_hash()
                );
                let mut row = ListRow::new(IconKind::Archive, &name, &desc);
                let tag = if rec.offloaded {
                    ui!(arena, t => Badge("Offloaded", tone: BadgeTone::Warning))
                } else {
                    ui!(arena, t => Badge("Backed up", tone: BadgeTone::Success))
                };
                let mut trailing = vec![tag];
                if rec.can_restore_local {
                    trailing.push(ui!(arena, t =>
                        Button("Restore", variant: ButtonVariant::Outline, size: ControlSize::Sm, on_click: msg(ACT_BACKUP_RESTORE_BASE + i as u64))
                    ));
                }
                row.trailing = trailing;
                row.build(arena, t)
            })
            .collect();
        ItemGroup::new(rows).gap(4.0).build(arena, t)
    };
    let history_card = kit::panel(
        arena,
        t,
        "Backup History",
        &plural(history.len() as u64, "record"),
        None,
        history_body,
    );

    // With no target yet, the setup form is the first thing to do, so it goes on top.
    let first_run = targets.is_empty();
    let (top_form, bottom_form) = if first_run {
        (Some(form_card), None)
    } else {
        (None, Some(form_card))
    };
    ui!(arena, t => Column(w_full, gap: t.space.md, children: [
        if let Some(b) = status_banner { b }
        if let Some(f) = top_form { f }
        options_card,
        if !first_run { targets_card }
        if let Some(f) = bottom_form { f }
        history_card,
    ]))
}
