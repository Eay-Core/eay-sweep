//! Persists automation rules as JSON and evaluates them into dry-run `ActionPlan` steps.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use sweep_domain::entities::action_plan::{ActionOperation, ActionPlan, ActionStep, RiskLevel};
use sweep_domain::entities::rules::{AutomationRule, RuleAction};
use sweep_domain::services::file_kind::{FileCategory, categorize};
use sweep_domain::services::safety_guard::SafetyGuard;
use sweep_domain::value_objects::exclusions::Exclusions;
use uuid::Uuid;

pub struct JsonRulesRepo {
    path: PathBuf,
}

impl JsonRulesRepo {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load_or_default(&self, home: Option<&Path>) -> Vec<AutomationRule> {
        if let Ok(text) = fs::read_to_string(&self.path)
            && let Ok(rules) = serde_json::from_str::<Vec<AutomationRule>>(&text)
        {
            return rules;
        }
        AutomationRule::defaults(home)
    }

    pub fn save(&self, rules: &[AutomationRule]) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(rules).map_err(|e| e.to_string())?;
        crate::fs_util::write_atomic(&self.path, &json).map_err(|e| e.to_string())
    }
}

/// Evaluates all enabled rules (or one rule) into a validated dry-run `ActionPlan`.
pub fn evaluate_rules(
    rules: &[AutomationRule],
    exclusions: &Exclusions,
) -> Result<ActionPlan, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut steps = Vec::new();
    let mut reclaimed = 0u64;

    for rule in rules.iter().filter(|r| r.enabled) {
        if !rule.folder.is_dir() {
            continue;
        }
        if SafetyGuard::validate_path(&rule.folder).is_err() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&rule.folder) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || exclusions.blocks(&p) {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_lowercase)
                .unwrap_or_default();
            if !rule.extensions.is_empty() && !rule.extensions.iter().any(|e| e == &ext) {
                continue;
            }
            let age_days = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| now.saturating_sub(d.as_secs() as i64).max(0) as u64 / 86_400)
                .unwrap_or(0);
            if age_days < rule.older_than_days {
                continue;
            }
            let size_mb = meta.len() / (1024 * 1024);
            if size_mb < rule.min_size_mb {
                continue;
            }

            match rule.action {
                RuleAction::Trash => {
                    reclaimed = reclaimed.saturating_add(meta.len());
                    steps.push(ActionStep {
                        step_id: Uuid::new_v4(),
                        operation: ActionOperation::Trash,
                        source_path: p,
                        destination_path: None,
                        risk_level: RiskLevel::Safe,
                        reason: format!("Rule: {}", rule.name),
                    });
                }
                RuleAction::ArchiveCategory => {
                    let fname_str = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let (cat, _) = categorize(&fname_str);
                    let cat_name = match cat {
                        FileCategory::Documents => "Documents",
                        FileCategory::Archives => "Archives",
                        FileCategory::Images => "Images",
                        FileCategory::Video => "Videos",
                        FileCategory::Audio => "Audio",
                        FileCategory::DiskImages => "Installers",
                        FileCategory::Code => "Code",
                        FileCategory::Other => "Other",
                    };
                    if let Some(fname) = p.file_name() {
                        let dest = rule.folder.join(cat_name).join(fname);
                        steps.push(ActionStep {
                            step_id: Uuid::new_v4(),
                            operation: ActionOperation::Move,
                            source_path: p,
                            destination_path: Some(dest),
                            risk_level: RiskLevel::Safe,
                            reason: format!("Rule: {} -> {cat_name}/", rule.name),
                        });
                    }
                }
            }
        }
    }

    let summary = format!("{} rule match(es) ready for review.", steps.len());
    let plan = ActionPlan {
        plan_id: Uuid::new_v4(),
        summary,
        estimated_reclaimed_bytes: reclaimed,
        steps,
    };
    SafetyGuard::validate_plan(&plan).map_err(|e| e.to_string())?;
    Ok(plan)
}
