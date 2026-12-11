# `eay-sweep` — AI Agent Tools & `ActionPlan` Contract

This document specifies the MCP / Tool Calling interface exposed by `eay-sweep` to `eay-core`, along with the transactional `ActionPlan` schema used to guarantee safe, reversible filesystem mutations.

---

## 1. Agent Execution Lifecycle (Safety-First Loop)

1. **Read-Only Exploration:** The `eay-core` agent inspects the target directory using strictly read-only tools (`sweep_scan_summary`, `sweep_find_duplicates`, `sweep_inspect_metadata`).
2. **Plan Proposal (`sweep_propose_action_plan`):** Instead of calling `move` or `delete` directly, the agent emits a structured `ActionPlan` containing ordered `ActionStep` items.
3. **Domain Validation (`SafetyGuard`):** `eay-sweep` validates every source and destination path against protected OS/user paths (`/System`, `C:\Windows`, `~/.ssh`, `.git` internals). Any violation immediately rejects the plan.
4. **User Dry-Run Approval:** The eayui desktop UI renders a visual diff (`Before -> After`, total space reclaimed, risk level). Execution only proceeds upon explicit user confirmation.
5. **Transactional Execution & Audit Log:** Each executed step is recorded in SQLite with its inverse operation so the user can trigger a 1-click rollback.

---

## 2. Scoped Tools Exposed to `eay-core`

| Tool Name | Mode | Purpose |
| :--- | :--- | :--- |
| `sweep_scan_summary` | Read-Only | Returns directory size breakdown, file extension distribution, and top space hogs. |
| `sweep_find_junk` | Read-Only | Detects known cache/build artifacts (`node_modules`, `target/`, `__pycache__`, stale installers). |
| `sweep_find_duplicates` | Read-Only | Runs the 3-stage BLAKE3 deduplicator and returns duplicate clusters. |
| `sweep_inspect_metadata` | Read-Only | Reads lightweight headers (EXIF date/camera, PDF title, file `mtime`/`atime`) without loading full file contents. |
| `sweep_propose_action_plan` | Proposal | Submits a structured `ActionPlan` for `SafetyGuard` validation and UI dry-run review. |

---

## 3. `ActionPlan` JSON Schema (Agent Output Contract)

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "title": "ActionPlan",
  "type": "object",
  "required": ["plan_id", "summary", "estimated_reclaimed_bytes", "steps"],
  "properties": {
    "plan_id": { "type": "string", "format": "uuid" },
    "summary": {
      "type": "string",
      "description": "Human-readable explanation of what this plan accomplishes."
    },
    "estimated_reclaimed_bytes": { "type": "integer", "minimum": 0 },
    "steps": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["step_id", "operation", "source_path", "risk_level", "reason"],
        "properties": {
          "step_id": { "type": "string", "format": "uuid" },
          "operation": {
            "type": "string",
            "enum": ["MOVE", "RENAME", "TRASH", "ARCHIVE_ZIP"]
          },
          "source_path": { "type": "string" },
          "destination_path": {
            "type": ["string", "null"],
            "description": "Required for MOVE, RENAME, and ARCHIVE_ZIP; null for TRASH."
          },
          "risk_level": {
            "type": "string",
            "enum": ["SAFE", "CAUTION"]
          },
          "reason": {
            "type": "string",
            "description": "Why this specific file is being acted upon."
          }
        }
      }
    }
  }
}
```
