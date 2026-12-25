//! `SweepApp::on_action`: what every button and menu item does.

use crate::*;
use sweep_application::use_cases::export_csv::{FileRow, duplicates_csv, files_csv};

impl SweepApp {
    /// Moves the Explorer to `dir`. Going above the open folder makes `dir` the open folder,
    /// unless the index in memory already covers it.
    fn browse(&mut self, dir: PathBuf) {
        self.explorer_selected = None;
        self.explorer_query.clear();
        if !dir.starts_with(&self.root) && self.worker.index_covering(&dir).is_none() {
            self.root = dir.clone();
        }
        self.explorer_dir = dir;
    }

    /// Exports what the Largest files page lists right now.
    fn export_files(&self) {
        let csv = if self.files_filtered() {
            files_csv(self.file_matches().iter().map(|f| FileRow {
                path: &f.path,
                bytes: f.size,
                modified_unix: Some(f.modified_unix),
            }))
        } else {
            let csv = self.with_report(|r| {
                files_csv(r.largest_files.iter().map(|f| FileRow {
                    path: &f.path,
                    bytes: f.bytes,
                    modified_unix: None,
                }))
            });
            let Some(csv) = csv else { return };
            csv
        };
        self.worker.export_csv("largest-files.csv", csv);
    }

    pub(crate) fn on_action(&mut self, action: ActionId) {
        let index = |base: ActionId| (action - base) as usize;
        if self.drives_at.elapsed() > DRIVES_TTL {
            self.drives = list_drives();
            self.drives_at = Instant::now();
        }
        match action {
            ACT_SCAN => self.rescan(),
            ACT_PALETTE_OPEN => {
                self.palette_open = true;
                self.palette_focus.set(true);
                self.palette_query.clear();
                self.palette_selected = 0;
            }
            ACT_PALETTE_TOGGLE => {
                self.on_action(if self.palette_open {
                    ACT_PALETTE_CLOSE
                } else {
                    ACT_PALETTE_OPEN
                });
            }
            ACT_PALETTE_CLOSE => {
                self.palette_open = false;
                self.palette_query.clear();
            }
            ACT_THEME_TOGGLE => {
                self.set_theme(if self.dark_mode {
                    ThemeChoice::Light
                } else {
                    ThemeChoice::Dark
                });
            }
            a if (ACT_THEME_BASE..ACT_THEME_BASE + 3).contains(&a) => {
                self.set_theme(ThemeChoice::ALL[index(ACT_THEME_BASE)]);
            }
            a if (ACT_BACKGROUND_BASE..ACT_BACKGROUND_BASE + 8).contains(&a) => {
                self.prefs.background = Background::ALL[index(ACT_BACKGROUND_BASE)];
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_GLASS_TOGGLE => {
                self.prefs.glass = !self.prefs.glass;
                self.apply_theme();
                self.prefs.save(prefs_file().as_deref());
            }
            a if (ACT_GLASS_BLUR_BASE..ACT_GLASS_BLUR_BASE + 3).contains(&a) => {
                self.prefs.glass_blur = GlassBlur::ALL[index(ACT_GLASS_BLUR_BASE)];
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_COPY_DONE => self
                .worker
                .notify("Copied", "It is on the clipboard.".into(), true),
            ACT_COPY_FAILED => {
                let why = "The system did not give access to the clipboard.";
                self.worker.notify("Copy failed", why.into(), false);
            }
            a if (ACT_CHART_MODE_BASE..ACT_CHART_MODE_BASE + 4).contains(&a) => {
                if let Some(&mode) = FileChartMode::ALL.get(index(ACT_CHART_MODE_BASE)) {
                    self.chart_mode = mode;
                }
            }
            ACT_CANCEL_SCAN => self.worker.cancel(&self.root),
            ACT_PICK_FOLDER => self.worker.pick_folder(FolderPurpose::Open, &self.root),
            ACT_TRASH_OPEN => {
                self.keep_open_app_caches();
                self.confirm_open = !self.selected.is_empty();
            }
            ACT_TRASH_CANCEL => self.confirm_open = false,
            ACT_TRASH_CONFIRM => {
                self.confirm_open = false;
                self.keep_open_app_caches();
                let items = self.selected_junk();
                self.selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                }
            }
            ACT_DUP_FIND => {
                self.dup_selected.clear();
                self.worker.find_duplicates(self.root.clone(), DUP_MIN_SIZE);
            }
            ACT_DUP_CANCEL => self.worker.cancel_duplicates(&self.root),
            ACT_DUP_KEEP_OLDEST | ACT_DUP_KEEP_NEWEST => {
                let rule = if action == ACT_DUP_KEEP_OLDEST {
                    KeepRule::Oldest
                } else {
                    KeepRule::Newest
                };
                if let Some(r) = self.dup_report() {
                    self.dup_selected = smart_select(&r.groups, rule).into_iter().collect();
                }
            }
            ACT_DUP_CLEAR => self.dup_selected.clear(),
            ACT_DUP_TRASH_OPEN => self.dup_confirm_open = !self.dup_selected.is_empty(),
            ACT_DUP_TRASH_CANCEL => self.dup_confirm_open = false,
            ACT_DUP_TRASH_CONFIRM => {
                self.dup_confirm_open = false;
                let items = self.selected_dups();
                self.dup_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "file");
                }
            }
            a if (ACT_SIZE_BASE..ACT_AGE_BASE).contains(&a) => {
                if let Some(&size) = SizeFilter::ALL.get(index(ACT_SIZE_BASE)) {
                    self.set_filter(FileFilter {
                        size,
                        ..self.file_filter
                    });
                }
            }
            a if (ACT_AGE_BASE..ACT_TYPE_BASE).contains(&a) => {
                if let Some(&age) = AgeFilter::ALL.get(index(ACT_AGE_BASE)) {
                    self.set_filter(FileFilter {
                        age,
                        ..self.file_filter
                    });
                }
            }
            a if (ACT_TYPE_BASE..ACT_FILES_REFRESH).contains(&a) => {
                if let Some(&category) = TYPE_CHOICES.get(index(ACT_TYPE_BASE)) {
                    self.set_filter(FileFilter {
                        category,
                        ..self.file_filter
                    });
                }
            }
            ACT_FILES_REFRESH => {
                self.file_selected.clear();
                self.file_anchor = None;
                self.worker.list_files(self.root.clone());
            }
            ACT_FILES_CANCEL => self.worker.cancel_files(&self.root),
            ACT_FILES_CLEAR => self.file_selected.clear(),
            ACT_FILES_TRASH_OPEN => self.files_confirm_open = !self.file_selected.is_empty(),
            ACT_FILES_TRASH_CANCEL => self.files_confirm_open = false,
            ACT_FILES_TRASH_CONFIRM => {
                self.files_confirm_open = false;
                let items = self.selected_files();
                self.file_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "file");
                }
            }
            ACT_SELECT_ALL => {
                let all = self.with_report(|r| r.junk.iter().map(|j| j.path.clone()).collect());
                self.selected = all.unwrap_or_default();
            }
            ACT_SELECT_NONE => self.selected.clear(),
            a if (ACT_TOAST_BASE..ACT_TOAST_BASE + SLOTS).contains(&a) => {
                self.toasts.dismiss(a - ACT_TOAST_BASE);
            }
            ACT_SIDEBAR_TOGGLE => self.sidebar_collapsed = !self.sidebar_collapsed,
            a if (ACT_PAGE_BASE..ACT_PAGE_BASE + PAGE_COUNT as u64).contains(&a) => {
                self.page = index(ACT_PAGE_BASE);
                if self.page == PAGE_TRASH
                    && let Some(trash) = trash_dir()
                    && !self.worker.has_result(&trash)
                {
                    self.worker.scan(trash);
                } else if self.page == PAGE_ORGANIZE && self.worker.ai_health().is_none() {
                    self.worker.check_ai_health();
                } else if self.page == PAGE_SYSTEM
                    && matches!(self.worker.system_state(), SystemState::Idle)
                {
                    self.worker.scan_system();
                } else if self.page == PAGE_DEV_DEEP
                    && matches!(self.worker.deep_state(), DeepState::Idle)
                {
                    self.worker.scan_deep_dev();
                } else if self.page == PAGE_EXPLORER && !self.explorer_dir.starts_with(&self.root) {
                    self.explorer_dir = self.root.clone();
                }
            }
            ACT_REPOS_SCAN => {
                self.repo_selected.clear();
                self.worker.scan_repos(self.root.clone());
            }
            ACT_REPO_SELECT_DORMANT => {
                if let ReposState::Ready(repos) = self.worker.repos_state() {
                    self.repo_selected = repos
                        .iter()
                        .filter(|r| r.idle_days >= 30 && !r.artifacts.is_empty())
                        .map(|r| r.path.clone())
                        .collect();
                }
            }
            ACT_REPO_TRASH_OPEN => self.repo_confirm_open = !self.repo_selected.is_empty(),
            ACT_REPO_TRASH_CANCEL => self.repo_confirm_open = false,
            ACT_REPO_TRASH_CONFIRM => {
                self.repo_confirm_open = false;
                let items = self.selected_repo_artifacts();
                self.repo_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                }
            }
            a if (ACT_REPO_FILTER_BASE..ACT_REPO_FILTER_BASE + 4).contains(&a) => {
                if let Some(&f) = RepoAgeFilter::ALL.get(index(ACT_REPO_FILTER_BASE)) {
                    self.repo_age_filter = f;
                }
            }
            ACT_APPS_SCAN => {
                self.app_confirm_idx = None;
                self.worker.scan_apps();
            }
            ACT_APP_REMOVE_CANCEL => self.app_confirm_idx = None,
            ACT_APP_REMOVE_CONFIRM => {
                self.refuse_open_app();
                if let Some((app, leftovers)) = self.pending_app_removal() {
                    self.app_confirm_idx = None;
                    self.worker.uninstall(self.root.clone(), app, leftovers);
                }
            }
            ACT_PLAN_LOCAL => {
                self.plan_excluded.clear();
                self.worker.draft_local_plan(self.root.clone());
            }
            ACT_PLAN_AI => {
                self.plan_excluded.clear();
                let prompt = if self.ai_prompt.trim().is_empty() {
                    AI_PRESETS[0].1.to_string()
                } else {
                    self.ai_prompt.trim().to_string()
                };
                self.worker.draft_ai_plan(self.root.clone(), prompt);
            }
            ACT_AI_HEALTH_CHECK => self.worker.check_ai_health(),
            a if (ACT_AI_PRESET_BASE..ACT_AI_PRESET_BASE + AI_PRESETS.len() as u64)
                .contains(&a) =>
            {
                if let Some(&(_, preset)) = AI_PRESETS.get(index(ACT_AI_PRESET_BASE)) {
                    self.ai_prompt = preset.to_string();
                }
            }
            ACT_SYS_REFRESH => self.worker.scan_system(),
            ACT_SYS_DEV_ONLY => self.sys_dev_only = !self.sys_dev_only,
            ACT_SYS_KILL_CANCEL => self.sys_kill_confirm = None,
            ACT_SYS_KILL_CONFIRM => {
                if let Some((pid, _)) = self.sys_kill_confirm.take() {
                    self.worker.kill_process(pid);
                }
            }
            ACT_DEEP_SCAN => {
                self.deep_selected.clear();
                self.worker.scan_deep_dev();
            }
            a if (ACT_DEEP_CAT_BASE..ACT_DEEP_CAT_BASE + 5).contains(&a) => {
                let i = index(ACT_DEEP_CAT_BASE);
                self.deep_cat_filter = if i == 0 {
                    None
                } else {
                    DeepCategory::ALL.get(i - 1).copied()
                };
            }
            ACT_DEEP_TRASH_OPEN => self.deep_confirm_open = !self.deep_selected.is_empty(),
            ACT_DEEP_TRASH_CANCEL => self.deep_confirm_open = false,
            ACT_DEEP_TRASH_CONFIRM => {
                self.deep_confirm_open = false;
                let items = self.selected_deep_items();
                self.deep_selected.clear();
                if !items.is_empty() {
                    self.worker.clean(self.root.clone(), items, "folder");
                    self.worker.scan_deep_dev();
                }
            }
            ACT_DEEP_DOCKER_PRUNE_OPEN => self.docker_prune_confirm_open = true,
            ACT_DEEP_DOCKER_PRUNE_CANCEL => self.docker_prune_confirm_open = false,
            ACT_DEEP_DOCKER_PRUNE_CONFIRM => {
                self.docker_prune_confirm_open = false;
                self.worker.prune_docker();
            }
            ACT_CLUTTER_SCAN => {
                self.clutter_selected.clear();
                self.worker.scan_clutter(self.root.clone());
            }
            a if (ACT_CLUTTER_KIND_BASE..ACT_CLUTTER_KIND_BASE + 5).contains(&a) => {
                let i = index(ACT_CLUTTER_KIND_BASE);
                self.clutter_filter = if i == 0 {
                    None
                } else {
                    ClutterKind::ALL.get(i - 1).copied()
                };
            }
            ACT_CLUTTER_SELECT_ALL => {
                if let ClutterState::Ready(items) = self.worker.clutter_state() {
                    self.clutter_selected = items
                        .iter()
                        .filter(|i| self.clutter_filter.is_none_or(|k| k == i.kind))
                        .map(|i| i.path.clone())
                        .collect();
                }
            }
            ACT_CLUTTER_CLEAR => self.clutter_selected.clear(),
            ACT_CLUTTER_TRASH_OPEN => self.clutter_confirm_open = !self.clutter_selected.is_empty(),
            ACT_CLUTTER_TRASH_CANCEL => self.clutter_confirm_open = false,
            ACT_CLUTTER_TRASH_CONFIRM => {
                self.clutter_confirm_open = false;
                let items = self.selected_clutter_items();
                let paths = self.clutter_selected.clone();
                self.clutter_selected.clear();
                if !items.is_empty() {
                    self.worker.prune_clutter(&paths);
                    self.worker.clean(self.root.clone(), items, "item");
                }
            }
            a if (ACT_RULE_AGE_BASE..ACT_RULE_AGE_BASE + 4).contains(&a) => {
                if let Some(&days) = RULE_AGE_CHOICES.get(index(ACT_RULE_AGE_BASE)) {
                    self.rule_age_days = days;
                }
            }
            a if (ACT_RULE_ACTION_BASE..ACT_RULE_ACTION_BASE + 2).contains(&a) => {
                self.rule_action = if index(ACT_RULE_ACTION_BASE) == 0 {
                    RuleAction::Trash
                } else {
                    RuleAction::ArchiveCategory
                };
            }
            ACT_RULE_ADD => {
                let name = self.rule_name.trim().to_string();
                let exts: Vec<String> = self
                    .rule_exts
                    .split(',')
                    .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect();
                let final_name = if name.is_empty() {
                    let ext_label = if exts.is_empty() {
                        "all files".to_string()
                    } else {
                        exts.join(", ")
                    };
                    format!("{} ({}d+)", ext_label, self.rule_age_days)
                } else {
                    name
                };
                let rule = AutomationRule {
                    id: Uuid::new_v4(),
                    name: final_name,
                    enabled: true,
                    folder: self.root.clone(),
                    extensions: exts,
                    older_than_days: self.rule_age_days,
                    min_size_mb: 0,
                    action: self.rule_action,
                };
                self.rule_name.clear();
                self.worker.add_rule(rule, rules_file().as_deref());
                if self.prefs.rule_auto_check {
                    self.worker.count_rule_matches();
                }
            }
            ACT_RULE_AUTO_TOGGLE => {
                self.prefs.rule_auto_check = !self.prefs.rule_auto_check;
                self.prefs.save(prefs_file().as_deref());
                if self.prefs.rule_auto_check {
                    self.rule_last_auto_check = Some(Instant::now());
                    self.worker.count_rule_matches();
                }
            }
            a if (ACT_RULE_DELETE_BASE..ACT_RULE_DELETE_BASE + SLOTS).contains(&a) => {
                self.worker
                    .delete_rule(index(ACT_RULE_DELETE_BASE), rules_file().as_deref());
                if self.prefs.rule_auto_check {
                    self.worker.count_rule_matches();
                }
            }
            ACT_PLAN_CLEAR => {
                self.plan_excluded.clear();
                self.worker.clear_plan();
            }
            ACT_PLAN_APPLY => {
                if let PlanState::Ready(plan) = self.worker.plan_state() {
                    let steps: Vec<_> = plan
                        .steps
                        .iter()
                        .filter(|s| !self.plan_excluded.contains(&s.step_id))
                        .cloned()
                        .collect();
                    self.plan_excluded.clear();
                    self.worker.apply_plan(self.root.clone(), steps);
                }
            }
            ACT_RULES_PREVIEW => {
                self.plan_excluded.clear();
                self.page = PAGE_ORGANIZE;
                self.worker.preview_rules();
            }
            a if (ACT_RULE_TOGGLE_BASE..ACT_RULE_TOGGLE_BASE + SLOTS).contains(&a) => {
                self.worker
                    .toggle_rule(index(ACT_RULE_TOGGLE_BASE), rules_file().as_deref());
            }
            ACT_UPDATE_CHECK => self.worker.check_for_updates(true),
            ACT_UPDATE_DOWNLOAD => {
                if let sweep_domain::entities::updater::UpdateStatus::Available(info) =
                    self.worker.update_status()
                {
                    self.worker.download_update(info);
                }
            }
            ACT_UPDATE_INSTALL => {
                if let sweep_domain::entities::updater::UpdateStatus::ReadyToInstall {
                    info,
                    path,
                } = self.worker.update_status()
                {
                    self.worker.apply_update(info, path);
                }
            }
            ACT_UPDATE_OPEN_URL => {
                let url = match self.worker.update_status() {
                    sweep_domain::entities::updater::UpdateStatus::Available(i)
                    | sweep_domain::entities::updater::UpdateStatus::Downloading(i)
                    | sweep_domain::entities::updater::UpdateStatus::ReadyToInstall {
                        info: i,
                        ..
                    } => i.html_url,
                    _ => "https://github.com/Eay-Core/eay-sweep/releases/latest".into(),
                };
                if let Err(e) = open_path(Path::new(&url)) {
                    self.worker.notify("Could not open browser", e, false);
                }
            }
            ACT_UPDATE_DISMISS => self.worker.dismiss_update_banner(),
            ACT_BACKUP_MODE_COPY => self.backup_mode = BackupMode::Copy,
            ACT_BACKUP_MODE_OFFLOAD => self.backup_mode = BackupMode::Offload,
            ACT_BACKUP_COMPRESS_TOGGLE => self.backup_compress = !self.backup_compress,
            a if (ACT_BACKUP_KIND_BASE..ACT_BACKUP_KIND_BASE + 4).contains(&a) => {
                if let Some(&k) = view::backup::TargetFormKind::ALL.get(index(ACT_BACKUP_KIND_BASE))
                {
                    self.backup_form_kind = k;
                }
            }
            ACT_BACKUP_PICK_LOCAL => {
                self.worker
                    .pick_folder(FolderPurpose::BackupTarget, &self.root);
            }
            ACT_BACKUP_ADD_TARGET => {
                let target = match self.backup_form_kind {
                    view::backup::TargetFormKind::Local => {
                        let p = self.backup_local_path.trim();
                        if p.is_empty() {
                            None
                        } else {
                            Some(BackupTarget::LocalFolder {
                                path: PathBuf::from(p),
                            })
                        }
                    }
                    view::backup::TargetFormKind::S3 => {
                        if self.backup_s3_endpoint.trim().is_empty()
                            || self.backup_s3_bucket.trim().is_empty()
                        {
                            None
                        } else {
                            Some(BackupTarget::S3Compatible {
                                endpoint: self.backup_s3_endpoint.trim().to_string(),
                                region: self.backup_s3_region.trim().to_string(),
                                bucket: self.backup_s3_bucket.trim().to_string(),
                                prefix: self.backup_s3_prefix.trim().to_string(),
                                access_key: self.backup_s3_access_key.trim().to_string(),
                                secret_key: self.backup_s3_secret_key.trim().to_string(),
                            })
                        }
                    }
                    view::backup::TargetFormKind::WebDav => {
                        if self.backup_dav_url.trim().is_empty() {
                            None
                        } else {
                            Some(BackupTarget::WebDav {
                                url: self.backup_dav_url.trim().to_string(),
                                username: self.backup_dav_user.trim().to_string(),
                                password: self.backup_dav_pass.clone(),
                            })
                        }
                    }
                    view::backup::TargetFormKind::Rclone => {
                        if self.backup_rclone_remote.trim().is_empty() {
                            None
                        } else {
                            Some(BackupTarget::Rclone {
                                remote: self.backup_rclone_remote.trim().to_string(),
                                path: self.backup_rclone_path.trim().to_string(),
                            })
                        }
                    }
                };
                if let Some(target) = target {
                    let name = if self.backup_name.trim().is_empty() {
                        target.kind_label().to_string()
                    } else {
                        self.backup_name.trim().to_string()
                    };
                    let id = self.worker.add_backup_target(name, target);
                    self.backup_active_target = Some(id);
                    self.backup_name.clear();
                    self.worker.notify(
                        "Target added",
                        "Backup target saved and selected.".into(),
                        true,
                    );
                } else {
                    self.worker.notify(
                        "Missing fields",
                        "Fill in the required destination details first.".into(),
                        false,
                    );
                }
            }
            ACT_BACKUP_RUN_ROOT => {
                if let Some(id) = self.backup_active_target {
                    self.worker.start_backup(
                        id,
                        self.root.clone(),
                        self.backup_mode,
                        self.backup_compress,
                    );
                }
            }
            ACT_EXPLORER_BACKUP | ACT_EXPLORER_OFFLOAD => {
                let mode = if action == ACT_EXPLORER_OFFLOAD {
                    BackupMode::Offload
                } else {
                    BackupMode::Copy
                };
                if let Some(id) = self.backup_active_target {
                    if let Some(entry) = self.explorer_selected_entry() {
                        self.worker
                            .start_backup(id, entry.path, mode, self.backup_compress);
                    }
                } else {
                    self.page = PAGE_BACKUP;
                    self.worker.notify(
                        "Configure a target first",
                        "Add a local drive, S3 bucket, WebDAV, or rclone remote.".into(),
                        false,
                    );
                }
            }
            a if (ACT_BACKUP_SELECT_BASE..ACT_BACKUP_SELECT_BASE + SLOTS).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_SELECT_BASE))
                {
                    self.backup_active_target = Some(t.id);
                }
            }
            a if (ACT_BACKUP_TEST_BASE..ACT_BACKUP_TEST_BASE + SLOTS).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_TEST_BASE))
                {
                    self.worker.test_backup_target(t.clone());
                }
            }
            a if (ACT_BACKUP_DELETE_BASE..ACT_BACKUP_DELETE_BASE + SLOTS).contains(&a) => {
                if let Some(t) = self
                    .worker
                    .backup_targets()
                    .get(index(ACT_BACKUP_DELETE_BASE))
                {
                    self.worker.remove_backup_target(t.id);
                    if self.backup_active_target == Some(t.id) {
                        // Fall back to the next saved target so Backup stays usable.
                        self.backup_active_target =
                            self.worker.backup_targets().first().map(|t| t.id);
                    }
                }
            }
            a if (ACT_BACKUP_RESTORE_BASE..ACT_BACKUP_RESTORE_BASE + SLOTS).contains(&a) => {
                if let Some(rec) = self
                    .worker
                    .backup_history()
                    .get(index(ACT_BACKUP_RESTORE_BASE))
                {
                    self.worker.restore_backup(rec.id);
                }
            }
            ACT_PREF_NOTIFY_SCAN => {
                self.prefs.notify_on_scan = !self.prefs.notify_on_scan;
                self.worker
                    .set_notification_prefs(self.prefs.notify_on_scan, self.prefs.notify_on_clean);
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_PREF_NOTIFY_CLEAN => {
                self.prefs.notify_on_clean = !self.prefs.notify_on_clean;
                self.worker
                    .set_notification_prefs(self.prefs.notify_on_scan, self.prefs.notify_on_clean);
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_PREF_AUTO_UPDATE => {
                self.prefs.auto_check_updates = !self.prefs.auto_check_updates;
                self.prefs.save(prefs_file().as_deref());
            }
            a if (ACT_PREF_TOAST_BASE..ACT_PREF_TOAST_BASE + 4).contains(&a) => {
                if let Some(&secs) = TOAST_DURATION_CHOICES.get(index(ACT_PREF_TOAST_BASE)) {
                    self.prefs.toast_secs = secs;
                    self.prefs.save(prefs_file().as_deref());
                }
            }
            ACT_CANCEL_ALL_JOBS => {
                self.worker.cancel_all();
                self.worker.notify(
                    "Cancelled",
                    "Stopped all running scans and index jobs.".into(),
                    true,
                );
            }
            ACT_MAP_OPEN_EXPLORER => {
                self.explorer_dir = self.root.clone();
                self.explorer_selected = None;
                self.explorer_query.clear();
                self.page = PAGE_EXPLORER;
            }
            ACT_INDEX_REFRESH => {
                self.worker
                    .index_folder(self.explorer_root().to_path_buf(), true);
            }
            ACT_INDEX_CANCEL => self.worker.cancel_index(self.explorer_root()),
            ACT_FILES_CLEAR_QUERY => self.files_query.clear(),
            ACT_EXPLORER_CLEAR_QUERY => self.explorer_query.clear(),
            ACT_EXPLORER_UP => {
                if let Some(parent) = self.explorer_dir.parent().map(Path::to_path_buf) {
                    self.browse(parent);
                }
            }
            a if (ACT_EXPLORER_SORT_BASE..ACT_EXPLORER_SORT_BASE + 3).contains(&a) => {
                if let Some(&s) = ExplorerSort::ALL.get(index(ACT_EXPLORER_SORT_BASE)) {
                    self.explorer_sort = s;
                }
            }
            ACT_EXPLORER_OPEN_DIR => {
                if let Some(entry) = self.explorer_selected_entry()
                    && entry.is_dir
                {
                    self.explorer_dir = entry.path;
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            ACT_EXPLORER_OPEN_FILE => {
                if let Some(entry) = self.explorer_selected_entry()
                    && let Err(e) = open_path(&entry.path)
                {
                    self.worker.notify("Could not open", e, false);
                }
            }
            ACT_EXPLORER_REVEAL => {
                if let Some(entry) = self.explorer_selected_entry()
                    && let Err(e) = reveal_in_file_manager(&entry.path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            ACT_EXPLORER_COPY_PATH => {
                if let Some(entry) = self.explorer_selected_entry() {
                    self.copy(ClipboardData::Text(entry.path.display().to_string()));
                }
            }
            ACT_EXPLORER_COPY_FILE => {
                if let Some(entry) = self.explorer_selected_entry() {
                    self.copy(ClipboardData::Files(vec![entry.path]));
                }
            }
            ACT_EXPLORER_SCAN_HERE => {
                if let Some(entry) = self.explorer_selected_entry() {
                    let dir = entry.folder().to_path_buf();
                    self.page = PAGE_OVERVIEW;
                    self.open(dir);
                }
            }
            ACT_EXCLUDE_ADD => self.worker.pick_folder(FolderPurpose::Exclude, &self.root),
            a if (ACT_EXCLUDE_REMOVE_BASE..ACT_EXCLUDE_REMOVE_BASE + SLOTS).contains(&a) => {
                let mut list = (*self.worker.exclusions()).clone();
                if list.remove(index(ACT_EXCLUDE_REMOVE_BASE)).is_some() {
                    self.apply_exclusions(list);
                }
            }
            ACT_EXPLORER_EXCLUDE => {
                if let Some(entry) = self.explorer_selected_entry()
                    && entry.is_dir
                {
                    self.exclude(entry.path);
                }
            }
            ACT_FILES_EXPORT => self.export_files(),
            ACT_DUP_EXPORT => {
                if let Some(r) = self.dup_report() {
                    self.worker.export_csv("duplicates.csv", duplicates_csv(&r));
                }
            }
            a if (ACT_FILES_SORT_BASE..ACT_FILES_SORT_BASE + 3).contains(&a) => {
                if let Some(&sort) = ExplorerSort::ALL.get(index(ACT_FILES_SORT_BASE)) {
                    self.files_sort = sort;
                }
            }
            ACT_FILES_SELECT_ALL => {
                let files = self.file_matches();
                if files.iter().all(|f| self.file_selected.contains(&f.path)) {
                    self.file_selected.clear();
                } else {
                    self.file_selected = files.iter().map(|f| f.path.clone()).collect();
                }
            }
            a if (ACT_GROWTH_BASE..ACT_GROWTH_BASE + SLOTS).contains(&a) => {
                let dir = self
                    .worker
                    .growth(&self.root)
                    .and_then(|g| {
                        g.changes
                            .get(index(ACT_GROWTH_BASE))
                            .map(|c| c.path.clone())
                    })
                    .filter(|p| p.is_dir());
                if let Some(dir) = dir {
                    self.open(dir);
                }
            }
            ACT_EXPLORER_TRASH_OPEN => {
                if self.explorer_selected_entry().is_some() {
                    self.explorer_confirm_open = true;
                }
            }
            ACT_EXPLORER_TRASH_CANCEL => self.explorer_confirm_open = false,
            ACT_EXPLORER_TRASH_CONFIRM => {
                self.explorer_confirm_open = false;
                if let Some(entry) = self.explorer_selected_entry() {
                    let item = TrashItem {
                        path: entry.path,
                        bytes: entry.size,
                        reason: "Removed from Storage Explorer".into(),
                    };
                    self.explorer_selected = None;
                    let noun = if entry.is_dir { "folder" } else { "file" };
                    self.worker.clean(self.root.clone(), vec![item], noun);
                }
            }
            a if a >= ACT_EXPLORE_LARGEST_BASE => {
                let target = self.with_report(|r| {
                    r.largest_files
                        .get(index(ACT_EXPLORE_LARGEST_BASE))
                        .map(|f| f.path.clone())
                });
                if let Some(Some(path)) = target {
                    self.show_in_explorer(path);
                }
            }
            a if a >= ACT_PALETTE_COPY_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_COPY_BASE)) {
                    self.copy(ClipboardData::Text(entry.path.display().to_string()));
                }
            }
            a if a >= ACT_PALETTE_REVEAL_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_REVEAL_BASE))
                    && let Err(e) = reveal_in_file_manager(&entry.path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            a if a >= ACT_EXPLORER_DRILL_BASE => {
                if let Some(entry) = self.explorer_entries().get(index(ACT_EXPLORER_DRILL_BASE))
                    && entry.is_dir
                {
                    self.explorer_dir = entry.path.clone();
                    self.explorer_selected = None;
                    self.explorer_query.clear();
                }
            }
            a if a >= ACT_PALETTE_FILE_BASE => {
                if let Some(entry) = self.palette_file_hits().get(index(ACT_PALETTE_FILE_BASE)) {
                    self.explorer_dir = entry.folder().to_path_buf();
                    self.explorer_selected = Some(entry.path.clone());
                    self.explorer_query.clear();
                    self.page = PAGE_EXPLORER;
                }
                self.palette_open = false;
                self.palette_query.clear();
            }
            a if a >= ACT_EXPLORER_CRUMB_BASE => {
                let crumbs: Vec<&Path> = self.explorer_dir.ancestors().collect();
                if let Some(dir) = crumbs.iter().rev().nth(index(ACT_EXPLORER_CRUMB_BASE)) {
                    let target = dir.to_path_buf();
                    self.browse(target);
                }
            }
            a if a >= ACT_EXPLORER_ROW_BASE => {
                if let Some(entry) = self.explorer_entries().get(index(ACT_EXPLORER_ROW_BASE)) {
                    self.explorer_selected = Some(entry.path.clone());
                }
            }
            a if a >= ACT_REVEAL_JUNK_BASE => {
                if let Some(path) = self
                    .with_report(|r| {
                        r.junk
                            .get(index(ACT_REVEAL_JUNK_BASE))
                            .map(|j| j.path.clone())
                    })
                    .flatten()
                    && let Err(e) = reveal_in_file_manager(&path)
                {
                    self.worker.notify("Could not reveal", e, false);
                }
            }
            a if a >= ACT_REVEAL_CLUTTER_BASE => {
                if let ClutterState::Ready(items) = self.worker.clutter_state()
                    && let Some(item) = items.get(index(ACT_REVEAL_CLUTTER_BASE))
                {
                    let _ = reveal_in_file_manager(&item.path);
                }
            }
            a if a >= ACT_REVEAL_APP_BASE => {
                if let AppsState::Ready(apps) = self.worker.apps_state()
                    && let Some(app) = apps.get(index(ACT_REVEAL_APP_BASE))
                {
                    let _ = reveal_in_file_manager(&app.app_path);
                }
            }
            a if a >= ACT_REVEAL_REPO_BASE => {
                if let ReposState::Ready(repos) = self.worker.repos_state()
                    && let Some(repo) = repos.get(index(ACT_REVEAL_REPO_BASE))
                {
                    let _ = reveal_in_file_manager(&repo.path);
                }
            }
            a if a >= ACT_REVEAL_LARGEST_BASE => {
                if let Some(path) = self
                    .with_report(|r| {
                        r.largest_files
                            .get(index(ACT_REVEAL_LARGEST_BASE))
                            .map(|f| f.path.clone())
                    })
                    .flatten()
                {
                    let _ = reveal_in_file_manager(&path);
                }
            }
            a if a >= ACT_CLUTTER_ITEM_BASE => {
                if let ClutterState::Ready(items) = self.worker.clutter_state()
                    && let Some(item) = items.get(index(ACT_CLUTTER_ITEM_BASE))
                    && !self.clutter_selected.remove(&item.path)
                {
                    self.clutter_selected.insert(item.path.clone());
                }
            }
            a if a >= ACT_DEEP_ITEM_BASE => {
                if let DeepState::Ready(report) = self.worker.deep_state()
                    && let Some(item) = report.items.get(index(ACT_DEEP_ITEM_BASE))
                    && !self.deep_selected.remove(&item.path)
                {
                    self.deep_selected.insert(item.path.clone());
                }
            }
            a if a >= ACT_SYS_KILL_BASE => {
                if let SystemState::Ready { snapshot, .. } = self.worker.system_state()
                    && let Some(proc_) = snapshot.processes.get(index(ACT_SYS_KILL_BASE))
                    && !proc_.protected
                {
                    self.sys_kill_confirm = Some((proc_.pid, proc_.name.clone()));
                }
            }
            a if a >= ACT_PLAN_STEP_BASE => {
                if let PlanState::Ready(plan) = self.worker.plan_state()
                    && let Some(step) = plan.steps.get(index(ACT_PLAN_STEP_BASE))
                    && !self.plan_excluded.remove(&step.step_id)
                {
                    self.plan_excluded.insert(step.step_id);
                }
            }
            a if a >= ACT_APP_TRASH_BASE => {
                self.app_confirm_idx = Some(index(ACT_APP_TRASH_BASE));
                self.refuse_open_app();
            }
            a if a >= ACT_REPO_ITEM_BASE => {
                if let ReposState::Ready(repos) = self.worker.repos_state()
                    && let Some(repo) = repos.get(index(ACT_REPO_ITEM_BASE))
                    && !self.repo_selected.remove(&repo.path)
                {
                    self.repo_selected.insert(repo.path.clone());
                }
            }
            ACT_OPEN_FDA => open_full_disk_access_settings(),
            ACT_FDA_HIDE => {
                self.prefs.hide_access_banner = true;
                self.prefs.save(prefs_file().as_deref());
            }
            ACT_EMPTY_TRASH_OPEN => self.empty_trash_open = true,
            ACT_EMPTY_TRASH_CANCEL => self.empty_trash_open = false,
            ACT_EMPTY_TRASH_CONFIRM => {
                self.empty_trash_open = false;
                if let Some(trash) = trash_dir() {
                    self.worker.empty_trash(trash);
                }
            }
            a if (ACT_ROOT_BASE..ACT_DRILL_BASE).contains(&a) => {
                if let Some(r) = self.roots.get(index(ACT_ROOT_BASE)).cloned() {
                    self.open(r);
                }
            }
            a if (ACT_DRILL_BASE..ACT_CRUMB_BASE).contains(&a) => {
                let item = self
                    .with_report(|r| {
                        r.children
                            .get(index(ACT_DRILL_BASE))
                            .map(|c| c.path.clone())
                    })
                    .flatten();
                match item {
                    Some(dir) if dir.is_dir() => self.open(dir),
                    Some(file) if file.is_file() => self.show_in_explorer(file),
                    _ => {}
                }
            }
            a if (ACT_CRUMB_BASE..ACT_GROUP_TOGGLE_BASE).contains(&a) => {
                let crumbs: Vec<&Path> = self.root.ancestors().collect();
                // Crumbs are shown root-first, ancestors() is leaf-first.
                if let Some(dir) = crumbs.iter().rev().nth(index(ACT_CRUMB_BASE)) {
                    let dir = dir.to_path_buf();
                    self.open(dir);
                }
            }
            a if (ACT_GROUP_TOGGLE_BASE..ACT_GROUP_EXPAND_BASE).contains(&a) => {
                if let Some(&kind) = JunkKind::ALL.get(index(ACT_GROUP_TOGGLE_BASE)) {
                    self.toggle_group(kind);
                }
            }
            a if (ACT_DRIVE_BASE..ACT_DRIVE_BASE + SLOTS).contains(&a) => {
                if let Some(d) = self.drives.get(index(ACT_DRIVE_BASE)) {
                    self.page = PAGE_OVERVIEW;
                    self.open(d.mount.clone());
                }
            }
            a if (ACT_GROUP_EXPAND_BASE..ACT_GROUP_EXPAND_BASE + 100).contains(&a) => {
                if let Some(&kind) = JunkKind::ALL.get(index(ACT_GROUP_EXPAND_BASE))
                    && !self.expanded.remove(&kind)
                {
                    self.expanded.insert(kind);
                }
            }
            a if a >= ACT_FILE_RANGE_BASE => {
                let files = self.file_matches();
                let to = index(ACT_FILE_RANGE_BASE);
                let from = files
                    .iter()
                    .position(|f| Some(&f.path) == self.file_anchor.as_ref())
                    .unwrap_or(to);
                if let Some(range) = files.get(from.min(to)..=from.max(to)) {
                    self.file_selected
                        .extend(range.iter().map(|f| f.path.clone()));
                }
            }
            a if a >= ACT_FILE_BASE => {
                if let Some(f) = self.file_matches().get(index(ACT_FILE_BASE)) {
                    if !self.file_selected.remove(&f.path) {
                        self.file_selected.insert(f.path.clone());
                    }
                    self.file_anchor = Some(f.path.clone());
                }
            }
            a if a >= ACT_DUP_FILE_BASE => self.toggle_dup_file(index(ACT_DUP_FILE_BASE)),
            a if (ACT_UNDO_BASE..ACT_UNDO_BASE + 10 * SLOTS).contains(&a) => {
                if let Some(r) = self.worker.history().get(index(ACT_UNDO_BASE)) {
                    self.worker.undo(r.id);
                }
            }
            a if a >= ACT_JUNK_BASE => {
                if let Some(path) = self
                    .with_report(|r| r.junk.get(index(ACT_JUNK_BASE)).map(|j| j.path.clone()))
                    .flatten()
                    && !self.selected.remove(&path)
                {
                    self.selected.insert(path);
                }
            }
            _ => {}
        }
    }
}
