//! Dry-run `ActionPlan` generation (local smart tidy + `eay-core` HTTP client) and execution.

use crate::exclusions::guard;
use crate::trash_executor::TrashExecutor;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use sweep_application::ports::FileOperationPort;
use sweep_domain::entities::action_plan::{ActionOperation, ActionPlan, ActionStep, RiskLevel};
use sweep_domain::entities::history::{CleanupRecord, HistoryItemKind, TrashedItem};
use sweep_domain::services::file_kind::{FileCategory, categorize};
use sweep_domain::services::safety_guard::SafetyGuard;
use sweep_domain::value_objects::exclusions::Exclusions;
use uuid::Uuid;

pub const DEFAULT_EAY_CORE_URL: &str = "http://127.0.0.1:20129";

/// Deterministic local organizer: sorts loose top-level files into clean category subfolders
/// and marks installers older than 30 days for Trash. Zero network required.
pub fn draft_local_organize_plan(folder: &Path) -> Result<ActionPlan, String> {
    SafetyGuard::validate_path(folder).map_err(|e| e.to_string())?;
    let rd = fs::read_dir(folder).map_err(|e| e.to_string())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut steps = Vec::new();
    let mut reclaimed = 0u64;

    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let age_days = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| now.saturating_sub(d.as_secs() as i64).max(0) as u64 / 86_400)
            .unwrap_or(0);
        let (cat, _) = categorize(&name);
        if cat == FileCategory::DiskImages && age_days >= 30 {
            reclaimed = reclaimed.saturating_add(meta.len());
            steps.push(ActionStep {
                step_id: Uuid::new_v4(),
                operation: ActionOperation::Trash,
                source_path: path,
                destination_path: None,
                risk_level: RiskLevel::Safe,
                reason: format!("Installer untouched for {age_days} days"),
            });
            continue;
        }

        let target_dir = match cat {
            FileCategory::DiskImages => "Installers",
            FileCategory::Archives => "Archives",
            FileCategory::Images => "Images",
            FileCategory::Video => "Videos",
            FileCategory::Audio => "Audio",
            FileCategory::Documents => "Documents",
            FileCategory::Code => "Code",
            FileCategory::Other => continue,
        };
        let dest = folder.join(target_dir).join(&name);
        if dest == path {
            continue;
        }
        steps.push(ActionStep {
            step_id: Uuid::new_v4(),
            operation: ActionOperation::Move,
            source_path: path,
            destination_path: Some(dest),
            risk_level: RiskLevel::Safe,
            reason: format!("Group into {target_dir}/"),
        });
    }

    let summary = if steps.is_empty() {
        format!("{} is already tidy.", folder.display())
    } else {
        format!(
            "Proposed {} step(s) for {} (smart local rules).",
            steps.len(),
            folder.display()
        )
    };
    let plan = ActionPlan {
        plan_id: Uuid::new_v4(),
        summary,
        estimated_reclaimed_bytes: reclaimed,
        steps,
    };
    SafetyGuard::validate_plan(&plan).map_err(|e| e.to_string())?;
    Ok(plan)
}

/// Asks a running local `eay-core` daemon (`http://127.0.0.1:20129`) to draft a dry-run
/// `ActionPlan` JSON for `folder` based on `prompt`. Falls back to clear error text if offline.
pub fn draft_eay_core_plan(
    endpoint: &str,
    folder: &Path,
    prompt: &str,
) -> Result<ActionPlan, String> {
    SafetyGuard::validate_path(folder).map_err(|e| e.to_string())?;
    let listing = summarize_top_level(folder)?;
    let (host, port, base_path) = parse_local_http_url(endpoint)?;

    let system = "You are eay-sweep's storage organizer. Reply with ONLY valid JSON matching ActionPlan: \
{\"plan_id\":\"<uuid>\",\"summary\":\"...\",\"estimated_reclaimed_bytes\":0,\"steps\":[{\"step_id\":\"<uuid>\",\"operation\":\"MOVE|RENAME|TRASH|ARCHIVE_ZIP\",\"source_path\":\"...\",\"destination_path\":\"...|null\",\"risk_level\":\"SAFE|CAUTION\",\"reason\":\"...\"}]}. \
When sorting by date prefer \"photo taken\" over \"modified\". Never invent paths not listed. Never target system or credential folders.";

    let user = format!(
        "Folder: {}\nFiles:\n{}\n\nRequest: {}",
        folder.display(),
        listing,
        prompt
    );
    let body = serde_json::json!({
        "model": "auto",
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
    });
    let payload = body.to_string();

    let path = format!("{}/v1/chat/completions", base_path.trim_end_matches('/'));
    let raw_resp = http_post_json(&host, port, &path, &payload)?;
    let json_val: serde_json::Value = serde_json::from_str(&raw_resp)
        .map_err(|e| format!("Invalid response from eay-core: {e}"))?;
    let content = json_val["choices"][0]["message"]["content"]
        .as_str()
        .ok_or_else(|| "eay-core response had no message content".to_string())?;
    let extracted = extract_json_object(content)?;
    let plan: ActionPlan = serde_json::from_str(extracted)
        .map_err(|e| format!("Could not parse ActionPlan JSON: {e}"))?;
    SafetyGuard::validate_plan(&plan).map_err(|e| e.to_string())?;
    Ok(plan)
}

/// Quick TCP + HTTP `/health` probe against a local `eay-core` endpoint (800ms connect timeout).
pub fn check_eay_core_health(endpoint: &str) -> Result<String, String> {
    use std::net::ToSocketAddrs;
    let (host, port, base_path) = parse_local_http_url(endpoint)?;
    let addr = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("Invalid address: {e}"))?
        .next()
        .ok_or_else(|| "Could not resolve eay-core address".to_string())?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
        .map_err(|_| format!("Offline ({host}:{port})"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    let path = format!("{}/health", base_path.trim_end_matches('/'));
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("Write error: {e}"))?;
    let mut raw = String::new();
    let _ = stream.read_to_string(&mut raw);
    let status = raw.lines().next().unwrap_or("no response");
    if status.contains(" 200") || status.contains(" 204") {
        Ok(format!("Online ({host}:{port})"))
    } else if raw.is_empty() {
        Ok(format!("Reachable ({host}:{port})"))
    } else {
        Ok(format!("Running ({status})"))
    }
}

/// Executes approved steps from an `ActionPlan` safely and returns a `CleanupRecord` for Undo.
pub async fn execute_plan_steps(
    root: &Path,
    steps: &[ActionStep],
    exclusions: &Exclusions,
) -> Result<(usize, Vec<String>, Option<CleanupRecord>), String> {
    let plan = ActionPlan {
        plan_id: Uuid::new_v4(),
        summary: String::new(),
        estimated_reclaimed_bytes: 0,
        steps: steps.to_vec(),
    };
    SafetyGuard::validate_plan(&plan).map_err(|e| e.to_string())?;

    let trash = TrashExecutor {
        exclusions: exclusions.clone(),
    };
    let mut succeeded = 0usize;
    let mut errors = Vec::new();
    let mut history_items = Vec::new();

    for step in steps {
        let paths = std::iter::once(&step.source_path).chain(&step.destination_path);
        if let Some((path, e)) = paths
            .filter_map(|p| Some((p, guard(exclusions, p).err()?)))
            .next()
        {
            errors.push(format!("{}: {e}", path.display()));
            continue;
        }
        match step.operation {
            ActionOperation::Trash => {
                let bytes = fs::metadata(&step.source_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                match trash.execute_step(step).await {
                    Ok(in_trash) => {
                        history_items.push(TrashedItem {
                            original: step.source_path.clone(),
                            in_trash,
                            bytes,
                            restored: false,
                            kind: HistoryItemKind::Trash,
                        });
                        succeeded += 1;
                    }
                    Err(e) => errors.push(format!("{}: {e}", step.source_path.display())),
                }
            }
            ActionOperation::Move | ActionOperation::Rename => {
                let Some(dest) = &step.destination_path else {
                    errors.push(format!(
                        "{}: missing destination",
                        step.source_path.display()
                    ));
                    continue;
                };
                if dest.exists() {
                    errors.push(format!("{}: destination already exists", dest.display()));
                    continue;
                }
                if let Some(parent) = dest.parent()
                    && let Err(e) = fs::create_dir_all(parent)
                {
                    errors.push(format!("{}: {e}", parent.display()));
                    continue;
                }
                let bytes = fs::metadata(&step.source_path)
                    .map(|m| m.len())
                    .unwrap_or(0);
                match fs::rename(&step.source_path, dest) {
                    Ok(()) => {
                        history_items.push(TrashedItem {
                            original: step.source_path.clone(),
                            in_trash: Some(dest.clone()),
                            bytes,
                            restored: false,
                            kind: HistoryItemKind::Move,
                        });
                        succeeded += 1;
                    }
                    Err(e) => errors.push(format!("{}: {e}", step.source_path.display())),
                }
            }
            ActionOperation::ArchiveZip => {
                let Some(dest) = &step.destination_path else {
                    errors.push(format!(
                        "{}: missing destination",
                        step.source_path.display()
                    ));
                    continue;
                };
                if let Some(parent) = dest.parent()
                    && let Err(e) = fs::create_dir_all(parent)
                {
                    errors.push(format!("{}: {e}", parent.display()));
                    continue;
                }
                match archive_single_entry(&step.source_path, dest) {
                    Ok(()) => succeeded += 1,
                    Err(e) => errors.push(format!("{}: {e}", step.source_path.display())),
                }
            }
        }
    }

    let has_moves = history_items
        .iter()
        .any(|i| i.kind == HistoryItemKind::Move);
    let noun = if has_moves { "step" } else { "item" };
    let record = (!history_items.is_empty())
        .then(|| CleanupRecord::new(root.to_path_buf(), noun, history_items));
    Ok((succeeded, errors, record))
}

fn archive_single_entry(source: &Path, dest: &Path) -> Result<(), String> {
    if dest.exists() {
        return Err("archive destination already exists".into());
    }
    #[cfg(unix)]
    {
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(dest)
            .arg("-C")
            .arg(source.parent().unwrap_or_else(|| Path::new(".")))
            .arg(source.file_name().unwrap_or_default())
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("tar archive failed".into());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        let _ = source;
        Err("Archive creation requires tar/zip support on this platform".into())
    }
}

fn summarize_top_level(folder: &Path) -> Result<String, String> {
    let rd = fs::read_dir(folder).map_err(|e| e.to_string())?;
    let mut lines = Vec::new();
    for entry in rd.flatten().take(80) {
        let p = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mut line = format!("{} ({} bytes", p.display(), meta.len());
        if let Some(t) = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        {
            line += &format!(", modified {}", crate::metadata::ymd(t.as_secs() as i64));
        }
        if let Some(taken) = crate::metadata::photo_taken(&p) {
            line += &format!(", photo taken {taken}");
        }
        lines.push(line + ")");
    }
    Ok(lines.join("\n"))
}

fn extract_json_object(text: &str) -> Result<&str, String> {
    let start = text
        .find('{')
        .ok_or_else(|| "No JSON object found in AI response".to_string())?;
    let end = text
        .rfind('}')
        .ok_or_else(|| "Incomplete JSON object in AI response".to_string())?;
    if end <= start {
        return Err("Malformed JSON object in AI response".into());
    }
    Ok(&text[start..=end])
}

fn parse_local_http_url(url: &str) -> Result<(String, u16, String), String> {
    let stripped = url
        .trim()
        .strip_prefix("http://")
        .ok_or_else(|| "Only http:// local eay-core endpoints are supported".to_string())?;
    let (authority, path) = match stripped.find('/') {
        Some(idx) => (&stripped[..idx], &stripped[idx..]),
        None => (stripped, ""),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h.to_string(),
            p.parse::<u16>().map_err(|_| "Invalid port".to_string())?,
        ),
        None => (authority.to_string(), 80),
    };
    Ok((host, port, path.to_string()))
}

fn http_post_json(host: &str, port: u16, path: &str, body: &str) -> Result<String, String> {
    // Retry once on transient gateway errors (502/503/504).
    let mut last_err = String::new();
    for attempt in 0..2 {
        match http_post_json_once(host, port, path, body) {
            Ok(resp) => return Ok(resp),
            Err((retryable, err)) => {
                last_err = err;
                if !retryable || attempt == 1 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(450));
            }
        }
    }
    Err(last_err)
}

fn http_post_json_once(
    host: &str,
    port: u16,
    path: &str,
    body: &str,
) -> Result<String, (bool, String)> {
    let mut stream = TcpStream::connect((host, port)).map_err(|e| {
        (
            false,
            format!("Could not reach eay-core at http://{host}:{port} ({e}). Use Smart Local Rules or start eay-core."),
        )
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nx-eay-app: eay-sweep\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| (true, e.to_string()))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| (true, e.to_string()))?;
    let (headers, resp_body) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| (false, "Invalid HTTP response from eay-core".to_string()))?;
    let decoded = if headers
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(resp_body)
    } else {
        resp_body.to_string()
    };
    let status_line = headers.lines().next().unwrap_or("unknown");
    if !status_line.contains(" 200") {
        let retryable = status_line.contains(" 502")
            || status_line.contains(" 503")
            || status_line.contains(" 504");
        let detail = extract_error_detail(&decoded);
        let msg = if detail.is_empty() {
            format!("eay-core returned {status_line}. Try again or use Smart Local Rules.")
        } else {
            format!("eay-core returned {status_line}: {detail}")
        };
        return Err((retryable, msg));
    }
    Ok(decoded)
}

fn decode_chunked(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size_line, after)) = rest.split_once("\r\n") {
        let hex = size_line.split(';').next().unwrap_or("").trim();
        let Ok(len) = usize::from_str_radix(hex, 16) else {
            return body.to_string();
        };
        if len == 0 || after.len() < len {
            break;
        }
        out.push_str(&after[..len]);
        rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
    }
    if out.is_empty() {
        body.to_string()
    } else {
        out
    }
}

fn extract_error_detail(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(msg) = v
            .pointer("/error/message")
            .or_else(|| v.get("message"))
            .or_else(|| v.get("error"))
            .and_then(|m| m.as_str())
    {
        return msg.chars().take(180).collect();
    }
    body.trim().chars().take(180).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_chunked_and_extracts_error_detail() {
        let chunked = "7\r\n{\"ok\":1\r\n1\r\n}\r\n0\r\n\r\n";
        assert_eq!(decode_chunked(chunked), "{\"ok\":1}");
        let err_json = r#"{"error":{"message":"upstream provider overloaded"}}"#;
        assert_eq!(
            extract_error_detail(err_json),
            "upstream provider overloaded"
        );
    }

    #[test]
    fn drafts_local_organize_plan_by_category() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("sweep-plan-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("photo.png"), [1u8; 64]).unwrap();
        fs::write(base.join("report.pdf"), [2u8; 128]).unwrap();
        fs::write(base.join("archive.zip"), [3u8; 256]).unwrap();

        let plan = draft_local_organize_plan(&base).unwrap();
        let _ = fs::remove_dir_all(&base);

        assert_eq!(plan.steps.len(), 3);
        assert!(
            plan.steps
                .iter()
                .all(|s| s.operation == ActionOperation::Move)
        );
    }

    #[test]
    fn extracts_json_from_markdown_fence() {
        let raw = "Sure!\n```json\n{\"plan_id\":\"1\",\"steps\":[]}\n```";
        assert_eq!(
            extract_json_object(raw).unwrap(),
            "{\"plan_id\":\"1\",\"steps\":[]}"
        );
    }

    #[tokio::test]
    async fn execute_move_step_records_and_undoes_cleanly() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("sweep-move-undo-{}", Uuid::new_v4()));
        fs::create_dir_all(&base).unwrap();
        let src = base.join("notes.pdf");
        let dst = base.join("Documents").join("notes.pdf");
        fs::write(&src, b"pdf-content").unwrap();

        let step = ActionStep {
            step_id: Uuid::new_v4(),
            operation: ActionOperation::Move,
            source_path: src.clone(),
            destination_path: Some(dst.clone()),
            risk_level: RiskLevel::Safe,
            reason: "Group into Documents/".into(),
        };

        let blocked = Exclusions::new([base.join("Documents")]);
        let (ok, errs, rec) = execute_plan_steps(&base, std::slice::from_ref(&step), &blocked)
            .await
            .unwrap();
        assert!(ok == 0 && errs.len() == 1 && rec.is_none() && src.exists());

        let (ok, errs, rec) = execute_plan_steps(&base, &[step], &Exclusions::default())
            .await
            .unwrap();
        assert_eq!(ok, 1);
        assert!(errs.is_empty());
        assert!(!src.exists() && dst.exists());

        let rec = rec.expect("cleanup record for move");
        assert!(rec.has_moves());
        assert_eq!(rec.noun, "step");
        let item = &rec.items[0];
        assert_eq!(item.kind, HistoryItemKind::Move);
        assert_eq!(item.in_trash.as_deref(), Some(dst.as_path()));
        assert_eq!(item.bytes, 11);

        TrashExecutor::default()
            .restore_moved(&dst, &src)
            .await
            .unwrap();
        assert!(src.exists() && !dst.exists());
        let _ = fs::remove_dir_all(&base);
    }
}
