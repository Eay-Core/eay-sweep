//! Background jobs for Git-Aware Repo Cleaner, App Uninstaller, AI ActionPlan,
//! Automation Rules, System Process/Port Inspector, Deep Dev & AI Caches, and Clutter Sweep.

use super::{Notice, Shared, Worker, lock, run};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use sweep_domain::entities::action_plan::{ActionPlan, ActionStep};
use sweep_domain::entities::apps::InstalledApp;
use sweep_domain::entities::clutter::ClutterItem;
use sweep_domain::entities::dev_deep::DeepDevReport;
use sweep_domain::entities::repo::GitRepoEntry;
use sweep_domain::entities::rules::AutomationRule;
use sweep_domain::entities::system::{ListeningPort, MemorySnapshot};
use sweep_infrastructure::action_plan::{
    DEFAULT_EAY_CORE_URL, check_eay_core_health, draft_eay_core_plan, draft_local_organize_plan,
    execute_plan_steps,
};
use sweep_infrastructure::apps::scan_installed_apps;
use sweep_infrastructure::clutter::scan_clutter;
use sweep_infrastructure::dev_deep::{prune_docker_build_cache, scan_deep_dev};
use sweep_infrastructure::exclusions::ensure_scannable;
use sweep_infrastructure::git_repos::scan_git_repos;
use sweep_infrastructure::rules_repo::{JsonRulesRepo, evaluate_rules};
use sweep_infrastructure::system::{list_listening_ports, snapshot_system, terminate_process};

#[derive(Clone)]
pub enum ReposState {
    Idle,
    Running { started: Instant },
    Ready(Arc<Vec<GitRepoEntry>>),
}

#[derive(Clone)]
pub enum AppsState {
    Idle,
    Running { started: Instant },
    Ready(Arc<Vec<InstalledApp>>),
}

#[derive(Clone)]
pub enum PlanState {
    Idle,
    Drafting {
        started: Instant,
        label: &'static str,
    },
    Applying {
        started: Instant,
    },
    Ready(Arc<ActionPlan>),
    Failed(String),
}

#[derive(Clone)]
pub enum SystemState {
    Idle,
    Running {
        started: Instant,
    },
    Ready {
        snapshot: Arc<MemorySnapshot>,
        ports: Arc<Vec<ListeningPort>>,
    },
}

#[derive(Clone)]
pub enum DeepState {
    Idle,
    Running {
        started: Instant,
        label: &'static str,
    },
    Ready(Arc<DeepDevReport>),
}

#[derive(Clone)]
pub enum ClutterState {
    Idle,
    Running { started: Instant },
    Ready(Arc<Vec<ClutterItem>>),
}

#[derive(Default)]
pub(super) struct ExtrasShared {
    repos_job: Option<Instant>,
    repos: Option<Arc<Vec<GitRepoEntry>>>,
    apps_job: Option<Instant>,
    apps: Option<Arc<Vec<InstalledApp>>>,
    plan_job: Option<(Instant, &'static str, bool)>, // (started, label, applying)
    plan: Option<Arc<ActionPlan>>,
    plan_err: Option<String>,
    ai_health: Option<Result<String, String>>,
    ai_health_busy: bool,
    rules: Vec<AutomationRule>,
    auto_rule_matches: Option<usize>,
    system_job: Option<Instant>,
    system_snapshot: Option<Arc<MemorySnapshot>>,
    system_ports: Option<Arc<Vec<ListeningPort>>>,
    deep_job: Option<(Instant, &'static str)>,
    deep: Option<Arc<DeepDevReport>>,
    clutter_job: Option<Instant>,
    clutter: Option<Arc<Vec<ClutterItem>>>,
}

impl ExtrasShared {
    /// Drops listings made with an older exclusion list.
    pub(super) fn clear_listings(&mut self) {
        self.repos = None;
        self.deep = None;
        self.clutter = None;
        self.plan = None;
    }
}

/// Drops the apps and leftovers that are gone after `paths` were removed.
pub(super) fn prune_apps(s: &mut Shared, paths: &HashSet<PathBuf>) {
    if let Some(apps) = &mut s.extras.apps {
        let apps = Arc::make_mut(apps);
        apps.retain(|a| a.app_path.exists());
        for app in apps {
            app.leftovers.retain(|l| !paths.contains(&l.path));
        }
    }
}

impl Worker {
    pub fn repos_state(&self) -> ReposState {
        let s = lock(&self.shared);
        if let Some(started) = s.extras.repos_job {
            return ReposState::Running { started };
        }
        match &s.extras.repos {
            Some(list) => ReposState::Ready(list.clone()),
            None => ReposState::Idle,
        }
    }

    pub fn scan_repos(&self, root: PathBuf) {
        {
            let mut s = lock(&self.shared);
            if s.extras.repos_job.is_some() {
                return;
            }
            s.extras.repos_job = Some(Instant::now());
        }
        self.spawn(move |worker| {
            let repos = scan_git_repos(&root, &worker.exclusions());
            let mut s = lock(&worker.shared);
            s.extras.repos_job = None;
            s.extras.repos = Some(Arc::new(repos));
        });
    }

    pub fn apps_state(&self) -> AppsState {
        let s = lock(&self.shared);
        if let Some(started) = s.extras.apps_job {
            return AppsState::Running { started };
        }
        match &s.extras.apps {
            Some(list) => AppsState::Ready(list.clone()),
            None => AppsState::Idle,
        }
    }

    pub fn scan_apps(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.apps_job.is_some() {
                return;
            }
            s.extras.apps_job = Some(Instant::now());
        }
        self.spawn(move |worker| {
            let apps = scan_installed_apps();
            let mut s = lock(&worker.shared);
            s.extras.apps_job = None;
            s.extras.apps = Some(Arc::new(apps));
        });
    }

    pub fn plan_state(&self) -> PlanState {
        let s = lock(&self.shared);
        if let Some((started, label, applying)) = s.extras.plan_job {
            return if applying {
                PlanState::Applying { started }
            } else {
                PlanState::Drafting { started, label }
            };
        }
        if let Some(err) = &s.extras.plan_err {
            return PlanState::Failed(err.clone());
        }
        match &s.extras.plan {
            Some(plan) => PlanState::Ready(plan.clone()),
            None => PlanState::Idle,
        }
    }

    pub fn clear_plan(&self) {
        let mut s = lock(&self.shared);
        s.extras.plan = None;
        s.extras.plan_err = None;
    }

    pub fn draft_local_plan(&self, folder: PathBuf) {
        {
            let mut s = lock(&self.shared);
            if s.extras.plan_job.is_some() {
                return;
            }
            s.extras.plan_err = None;
            s.extras.plan_job = Some((Instant::now(), "Smart local tidy", false));
        }
        self.spawn(move |worker| {
            let res = worker.draft(&folder, || draft_local_organize_plan(&folder));
            let mut s = lock(&worker.shared);
            s.extras.plan_job = None;
            match res {
                Ok(plan) => s.extras.plan = Some(Arc::new(plan)),
                Err(e) => s.extras.plan_err = Some(e),
            }
        });
    }

    pub fn draft_ai_plan(&self, folder: PathBuf, prompt: String) {
        {
            let mut s = lock(&self.shared);
            if s.extras.plan_job.is_some() {
                return;
            }
            s.extras.plan_err = None;
            s.extras.plan_job = Some((Instant::now(), "Asking eay-core", false));
        }
        let endpoint =
            std::env::var("EAY_CORE_URL").unwrap_or_else(|_| DEFAULT_EAY_CORE_URL.to_string());
        self.spawn(move |worker| {
            let res = worker.draft(&folder, || draft_eay_core_plan(&endpoint, &folder, &prompt));
            let mut s = lock(&worker.shared);
            s.extras.plan_job = None;
            match res {
                Ok(plan) => s.extras.plan = Some(Arc::new(plan)),
                Err(e) => s.extras.plan_err = Some(e),
            }
        });
    }

    /// Runs `make` unless `folder` is excluded, and leaves out steps that would touch an
    /// excluded folder.
    fn draft(
        &self,
        folder: &Path,
        make: impl FnOnce() -> Result<ActionPlan, String>,
    ) -> Result<ActionPlan, String> {
        let exclusions = self.exclusions();
        ensure_scannable(&exclusions, folder).map_err(|e| e.to_string())?;
        let mut plan = make()?;
        plan.steps.retain(|s| {
            !exclusions.blocks(&s.source_path)
                && !s
                    .destination_path
                    .as_deref()
                    .is_some_and(|d| exclusions.contains(d))
        });
        Ok(plan)
    }

    pub fn apply_plan(&self, root: PathBuf, steps: Vec<ActionStep>) {
        if steps.is_empty() {
            return;
        }
        {
            let mut s = lock(&self.shared);
            if s.extras.plan_job.is_some() {
                return;
            }
            s.extras.plan_job = Some((Instant::now(), "Applying plan", true));
        }
        self.spawn(move |worker| {
            let exclusions = worker.exclusions();
            let res = run(execute_plan_steps(&root, &steps, &exclusions)).and_then(|r| r);
            if let Ok((_, _, Some(record))) = &res {
                let moved = record.items.iter().map(|i| i.original.clone()).collect();
                worker.files_removed(&moved);
            }
            let mut s = lock(&worker.shared);
            s.extras.plan_job = None;
            s.extras.plan = None;
            match res {
                Ok((ok_count, errors, record)) => {
                    if let Some(rec) = record {
                        s.records.push(rec);
                    }
                    let mut text = format!("Applied {ok_count} step(s).");
                    if let Some(first_err) = errors.first() {
                        text += &format!(" {} failed (e.g. {first_err}).", errors.len());
                    }
                    s.notices.push(Notice {
                        title: if errors.is_empty() {
                            "Plan applied"
                        } else {
                            "Plan finished with errors"
                        },
                        text,
                        ok: errors.is_empty(),
                    });
                }
                Err(e) => {
                    s.extras.plan_err = Some(e.clone());
                    s.notices.push(Notice {
                        title: "Plan failed",
                        text: e,
                        ok: false,
                    });
                }
            }
            drop(s);
            worker.save_history();
            worker.scan(root);
        });
    }

    pub fn init_rules(&self, rules_file: Option<&Path>, home: Option<&Path>) {
        let loaded = rules_file.map_or_else(
            || AutomationRule::defaults(home),
            |p| JsonRulesRepo::new(p.to_path_buf()).load_or_default(home),
        );
        lock(&self.shared).extras.rules = loaded;
    }

    pub fn rules(&self) -> Vec<AutomationRule> {
        lock(&self.shared).extras.rules.clone()
    }

    pub fn toggle_rule(&self, idx: usize, rules_file: Option<&Path>) {
        let snapshot = {
            let mut s = lock(&self.shared);
            if let Some(rule) = s.extras.rules.get_mut(idx) {
                rule.enabled = !rule.enabled;
            }
            s.extras.rules.clone()
        };
        if let Some(p) = rules_file {
            let _ = JsonRulesRepo::new(p.to_path_buf()).save(&snapshot);
        }
    }

    pub fn preview_rules(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.plan_job.is_some() {
                return;
            }
            s.extras.plan_err = None;
            s.extras.plan_job = Some((Instant::now(), "Evaluating rules", false));
        }
        let rules = self.rules();
        self.spawn(move |worker| {
            let res = evaluate_rules(&rules, &worker.exclusions());
            let mut s = lock(&worker.shared);
            s.extras.plan_job = None;
            match res {
                Ok(plan) => s.extras.plan = Some(Arc::new(plan)),
                Err(e) => s.extras.plan_err = Some(e),
            }
        });
    }

    pub fn add_rule(&self, rule: AutomationRule, rules_file: Option<&Path>) {
        let snapshot = {
            let mut s = lock(&self.shared);
            s.extras.rules.push(rule);
            s.extras.rules.clone()
        };
        if let Some(p) = rules_file {
            let _ = JsonRulesRepo::new(p.to_path_buf()).save(&snapshot);
        }
    }

    pub fn delete_rule(&self, idx: usize, rules_file: Option<&Path>) {
        let snapshot = {
            let mut s = lock(&self.shared);
            if idx < s.extras.rules.len() {
                s.extras.rules.remove(idx);
            }
            s.extras.rules.clone()
        };
        if let Some(p) = rules_file {
            let _ = JsonRulesRepo::new(p.to_path_buf()).save(&snapshot);
        }
    }

    pub fn auto_rule_matches(&self) -> Option<usize> {
        lock(&self.shared).extras.auto_rule_matches
    }

    pub fn count_rule_matches(&self) {
        let rules = self.rules();
        self.spawn(move |worker| {
            if let Ok(plan) = evaluate_rules(&rules, &worker.exclusions()) {
                let n = plan.steps.len();
                let before = lock(&worker.shared).extras.auto_rule_matches.replace(n);
                if n > before.unwrap_or(0) {
                    let text = format!("{n} file(s) match your rules. Open Rules to preview them.");
                    worker.notify("Cleanup rules", text, true);
                }
            }
        });
    }

    pub fn ai_health(&self) -> Option<Result<String, String>> {
        lock(&self.shared).extras.ai_health.clone()
    }

    pub fn check_ai_health(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.ai_health_busy {
                return;
            }
            s.extras.ai_health_busy = true;
        }
        let endpoint =
            std::env::var("EAY_CORE_URL").unwrap_or_else(|_| DEFAULT_EAY_CORE_URL.to_string());
        self.spawn(move |worker| {
            let res = check_eay_core_health(&endpoint);
            let mut s = lock(&worker.shared);
            s.extras.ai_health_busy = false;
            s.extras.ai_health = Some(res);
        });
    }

    pub fn system_state(&self) -> SystemState {
        let s = lock(&self.shared);
        if let Some(started) = s.extras.system_job {
            return SystemState::Running { started };
        }
        if let (Some(snapshot), Some(ports)) = (&s.extras.system_snapshot, &s.extras.system_ports) {
            return SystemState::Ready {
                snapshot: snapshot.clone(),
                ports: ports.clone(),
            };
        }
        SystemState::Idle
    }

    pub fn scan_system(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.system_job.is_some() {
                return;
            }
            s.extras.system_job = Some(Instant::now());
        }
        self.spawn(move |worker| {
            let snapshot = snapshot_system();
            let ports = list_listening_ports();
            let mut s = lock(&worker.shared);
            s.extras.system_job = None;
            s.extras.system_snapshot = Some(Arc::new(snapshot));
            s.extras.system_ports = Some(Arc::new(ports));
        });
    }

    pub fn kill_process(&self, pid: u32) {
        self.spawn(move |worker| {
            let res = terminate_process(pid);
            let mut s = lock(&worker.shared);
            s.notices.push(match res {
                Ok(()) => Notice {
                    title: "Quit signal sent",
                    text: format!("Sent SIGTERM to process {pid}."),
                    ok: true,
                },
                Err(e) => Notice {
                    title: "Could not quit process",
                    text: e,
                    ok: false,
                },
            });
            drop(s);
            std::thread::sleep(std::time::Duration::from_millis(250));
            worker.scan_system();
        });
    }

    pub fn deep_state(&self) -> DeepState {
        let s = lock(&self.shared);
        if let Some((started, label)) = s.extras.deep_job {
            return DeepState::Running { started, label };
        }
        match &s.extras.deep {
            Some(report) => DeepState::Ready(report.clone()),
            None => DeepState::Idle,
        }
    }

    pub fn scan_deep_dev(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.deep_job.is_some() {
                return;
            }
            s.extras.deep_job = Some((Instant::now(), "Scanning deep dev & AI caches"));
        }
        self.spawn(move |worker| {
            let report = scan_deep_dev(&worker.exclusions());
            let mut s = lock(&worker.shared);
            s.extras.deep_job = None;
            s.extras.deep = Some(Arc::new(report));
        });
    }

    pub fn prune_docker(&self) {
        {
            let mut s = lock(&self.shared);
            if s.extras.deep_job.is_some() {
                return;
            }
            s.extras.deep_job = Some((Instant::now(), "Pruning Docker build cache"));
        }
        self.spawn(move |worker| {
            let res = prune_docker_build_cache();
            let mut s = lock(&worker.shared);
            s.extras.deep_job = None;
            s.notices.push(match res {
                Ok(msg) => Notice {
                    title: "Docker cache pruned",
                    text: msg,
                    ok: true,
                },
                Err(e) => Notice {
                    title: "Docker prune failed",
                    text: e,
                    ok: false,
                },
            });
            drop(s);
            worker.scan_deep_dev();
        });
    }

    pub fn clutter_state(&self) -> ClutterState {
        let s = lock(&self.shared);
        if let Some(started) = s.extras.clutter_job {
            return ClutterState::Running { started };
        }
        match &s.extras.clutter {
            Some(list) => ClutterState::Ready(list.clone()),
            None => ClutterState::Idle,
        }
    }

    pub fn scan_clutter(&self, root: PathBuf) {
        {
            let mut s = lock(&self.shared);
            if s.extras.clutter_job.is_some() {
                return;
            }
            s.extras.clutter_job = Some(Instant::now());
        }
        self.spawn(move |worker| {
            let items = scan_clutter(&root, &worker.exclusions());
            let mut s = lock(&worker.shared);
            s.extras.clutter_job = None;
            s.extras.clutter = Some(Arc::new(items));
        });
    }

    pub fn prune_clutter(&self, paths: &HashSet<PathBuf>) {
        let mut s = lock(&self.shared);
        if let Some(list) = &s.extras.clutter {
            let kept: Vec<_> = list
                .iter()
                .filter(|item| !paths.contains(&item.path))
                .cloned()
                .collect();
            s.extras.clutter = Some(Arc::new(kept));
        }
    }
}
