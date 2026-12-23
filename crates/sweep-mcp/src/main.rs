//! Stdio JSON-RPC 2.0 MCP server exposing `eay-sweep` storage tools to `eay-core` and `eay-workspace`.
//!
//! All inspection tools are strictly read-only. Proposals pass through `SafetyGuard::validate_plan`.

use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::Arc;
use sweep_application::use_cases::analyze_disk::AnalyzeDiskUseCase;
use sweep_application::use_cases::find_duplicates::{DupProgress, FindDuplicatesUseCase};
use sweep_domain::entities::action_plan::ActionPlan;
use sweep_domain::services::safety_guard::SafetyGuard;
use sweep_domain::value_objects::exclusions::Exclusions;
use sweep_infrastructure::apps::scan_installed_apps;
use sweep_infrastructure::clutter::scan_clutter;
use sweep_infrastructure::dev_deep::scan_deep_dev;
use sweep_infrastructure::exclusions::{ensure_scannable, exclusions_file, guard, load_exclusions};
use sweep_infrastructure::git_repos::scan_git_repos;
use sweep_infrastructure::hasher::Blake3Hasher;
use sweep_infrastructure::scanner::JwalkScanner;
use sweep_infrastructure::system::{list_listening_ports, snapshot_system};

fn main() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line in stdin.lock().lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req["method"].as_str().unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // Notifications have no id and expect no response.
        if req.get("id").is_none() && method.starts_with("notifications/") {
            continue;
        }

        let response = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "eay-sweep",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tool_definitions() }
            }),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let call = rt.block_on(handle_tool_call(name, &args));
                match call {
                    Ok(payload) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": serde_json::to_string_pretty(&payload).unwrap_or_default() }],
                            "isError": false
                        }
                    }),
                    Err(msg) => json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": msg }],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Unknown method: {method}") }
            }),
        };

        let _ = writeln!(out, "{response}");
        let _ = out.flush();
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "sweep_scan_summary",
            "description": "Read-only directory size breakdown, file categories, and largest items.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "sweep_find_junk",
            "description": "Read-only detection of rebuildable cache and build-artifact folders.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "sweep_find_duplicates",
            "description": "Read-only 3-stage BLAKE3 duplicate file detector.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "min_size_bytes": { "type": "integer", "default": 1048576 }
                }
            }
        },
        {
            "name": "sweep_inspect_metadata",
            "description": "Read-only file metadata inspection (size, modified time, type, photo capture date from EXIF).",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "sweep_find_stale_repos",
            "description": "Finds Git repositories and measures regenerable build artifacts without touching source code or .git.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "min_idle_days": { "type": "integer", "default": 0 }
                }
            }
        },
        {
            "name": "sweep_list_apps",
            "description": "Lists installed desktop apps with matched leftover cache and data folders.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sweep_propose_action_plan",
            "description": "Validates a dry-run ActionPlan against SafetyGuard without mutating disk.",
            "inputSchema": {
                "type": "object",
                "required": ["plan"],
                "properties": { "plan": { "type": "object" } }
            }
        },
        {
            "name": "sweep_system_processes",
            "description": "Read-only snapshot of RAM, swap, CPU, top memory-consuming processes, and listening TCP ports.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sweep_find_deep_dev",
            "description": "Read-only scan of AI model caches (Ollama, HuggingFace, LM Studio, Whisper, Torch), Xcode/Simulator caches, global dev caches, and Docker disk usage.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "sweep_find_clutter",
            "description": "Read-only clutter scan detecting screenshots, empty folders, zero-byte files (skipping marker files), and broken symlinks.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        }
    ])
}

async fn handle_tool_call(name: &str, args: &Value) -> Result<Value, String> {
    match name {
        "sweep_scan_summary" => {
            let path = required_path(args)?;
            let scanner = Arc::new(JwalkScanner::new(exclusions()?));
            let report = AnalyzeDiskUseCase::new(scanner)
                .analyze(path)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "root": report.root,
                "total_bytes": report.total_bytes,
                "file_count": report.file_count,
                "dir_count": report.dir_count,
                "junk_count": report.junk.len(),
                "junk_bytes": report.junk.iter().map(|j| j.bytes).sum::<u64>(),
                "top_children": report.children.iter().take(15).map(|c| json!({
                    "path": c.path,
                    "bytes": c.bytes
                })).collect::<Vec<_>>()
            }))
        }
        "sweep_find_junk" => {
            let path = required_path(args)?;
            let scanner = Arc::new(JwalkScanner::new(exclusions()?));
            let report = AnalyzeDiskUseCase::new(scanner)
                .analyze(path)
                .await
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "root": report.root,
                "items": report.junk.iter().map(|j| json!({
                    "path": j.path,
                    "kind": j.kind.label(),
                    "bytes": j.bytes
                })).collect::<Vec<_>>()
            }))
        }
        "sweep_find_duplicates" => {
            let path = required_path(args)?;
            let min_size = args["min_size_bytes"].as_u64().unwrap_or(1_048_576);
            let scanner = Arc::new(JwalkScanner::new(exclusions()?));
            let progress = DupProgress::default();
            let report = FindDuplicatesUseCase::new(scanner, Arc::new(Blake3Hasher))
                .find(path, min_size, &progress)
                .map_err(|e| e.to_string())?;
            Ok(json!({
                "wasted_bytes": report.wasted_bytes(),
                "groups": report.groups.iter().take(50).map(|g| json!({
                    "size": g.size,
                    "files": g.files.iter().map(|f| &f.path).collect::<Vec<_>>()
                })).collect::<Vec<_>>()
            }))
        }
        "sweep_inspect_metadata" => {
            let path = required_path(args)?;
            let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            Ok(json!({
                "path": path,
                "is_dir": meta.is_dir(),
                "is_file": meta.is_file(),
                "bytes": meta.len(),
                "modified_unix": modified,
                "photo_taken": sweep_infrastructure::metadata::photo_taken(path)
            }))
        }
        "sweep_find_stale_repos" => {
            let path = required_path(args)?;
            let list = scannable(path)?;
            let min_idle = args["min_idle_days"].as_u64().unwrap_or(0);
            let repos: Vec<_> = scan_git_repos(path, &list)
                .into_iter()
                .filter(|r| r.idle_days >= min_idle)
                .collect();
            Ok(json!({ "repos": repos }))
        }
        "sweep_list_apps" => {
            let apps = scan_installed_apps();
            Ok(json!({ "apps": apps }))
        }
        "sweep_propose_action_plan" => {
            let plan: ActionPlan = serde_json::from_value(args["plan"].clone())
                .map_err(|e| format!("Invalid ActionPlan: {e}"))?;
            SafetyGuard::validate_plan(&plan).map_err(|e| e.to_string())?;
            reject_excluded(&plan, &*exclusions()?)?;
            Ok(json!({
                "validated": true,
                "plan_id": plan.plan_id,
                "step_count": plan.steps.len(),
                "estimated_reclaimed_bytes": plan.estimated_reclaimed_bytes,
                "plan": plan
            }))
        }
        "sweep_system_processes" => {
            let snapshot = snapshot_system();
            let ports = list_listening_ports();
            Ok(json!({
                "memory": snapshot,
                "listening_ports": ports
            }))
        }
        "sweep_find_deep_dev" => {
            let report = scan_deep_dev(&*exclusions()?);
            Ok(json!({
                "total_bytes": report.total_bytes(),
                "items": report.items,
                "docker_available": report.docker_available,
                "docker_rows": report.docker_rows
            }))
        }
        "sweep_find_clutter" => {
            let path = required_path(args)?;
            let list = scannable(path)?;
            let items = scan_clutter(path, &list);
            Ok(json!({
                "root": path,
                "count": items.len(),
                "items": items
            }))
        }
        other => Err(format!("Unknown tool: {other}")),
    }
}

/// The desktop app's list of folders never to scan or clean, read again for every call so a
/// change applies at once.
fn exclusions() -> Result<Arc<Exclusions>, String> {
    exclusions_file()
        .map_or_else(|| Ok(Exclusions::default()), |f| load_exclusions(&f))
        .map(Arc::new)
        .map_err(|e| format!("The exclusion list can't be read, so nothing is scanned: {e}"))
}

/// The exclusion list, or an error when `path` itself is on it.
fn scannable(path: &Path) -> Result<Arc<Exclusions>, String> {
    let list = exclusions()?;
    ensure_scannable(&list, path).map_err(|e| e.to_string())?;
    Ok(list)
}

fn reject_excluded(plan: &ActionPlan, list: &Exclusions) -> Result<(), String> {
    for step in &plan.steps {
        let paths = std::iter::once(&step.source_path).chain(&step.destination_path);
        for path in paths {
            guard(list, path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

fn required_path(args: &Value) -> Result<&Path, String> {
    let raw = args["path"]
        .as_str()
        .ok_or_else(|| "Missing required argument: path".to_string())?;
    let p = Path::new(raw);
    SafetyGuard::validate_path(p).map_err(|e| e.to_string())?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_that_touch_an_excluded_folder_are_refused() {
        let plan: ActionPlan = serde_json::from_value(json!({
            "plan_id": "00000000-0000-0000-0000-000000000001", "summary": "",
            "estimated_reclaimed_bytes": 0,
            "steps": [{
                "step_id": "00000000-0000-0000-0000-000000000002", "operation": "MOVE", "source_path": "/d/a.txt",
                "destination_path": "/d/keep/a.txt", "reason": "", "risk_level": "SAFE"
            }]
        }))
        .unwrap();
        assert!(reject_excluded(&plan, &Exclusions::new(["/d/other".into()])).is_ok());
        assert!(reject_excluded(&plan, &Exclusions::new(["/d/keep".into()])).is_err());
    }
}
