# `eay-sweep` — Clean Architecture Blueprint (Rust)

This document defines the technical architecture for **`eay-sweep`**, a desktop storage manager, junk/cache cleaner, file deduplicator, and AI-powered file organizer integrated into the **`eay-core`** ecosystem.

---

## 1. Architectural Philosophy & Principles

1. **The Dependency Rule:** Source code dependencies must only point inward (`Presentation / Infrastructure` -> `Application` -> `Domain`). The `Domain` layer must remain completely agnostic of Tauri, SQLite, HTTP, or OS-specific APIs.
2. **Zero-Cost Abstractions & Parallelism:** CPU- and I/O-intensive workloads—such as filesystem traversal, hashing (BLAKE3), and junk signature matching—execute in parallel within the `Infrastructure` layer using `rayon` and `jwalk`, never blocking the `tokio` async runtime or the UI thread.
3. **Safety-First Execution:** Every destructive or mutating operation (bulk deletion, file moves, or AI-driven batch renames) must pass through a dry-run preview, a trash-first fallback, and a transactional audit log to guarantee 1-click rollback.
4. **Core-Native AI Integration:** `eay-sweep` does not manage LLM providers or routing directly. Instead, it acts as a domain-specific tool host and client connected to the `eay-core` daemon via an infrastructure adapter.

---

## 2. Dependency Flow Diagram

```text
+-----------------------------------------------------------------------+
|                     PRESENTATION / INTERFACE LAYER                    |
|        (Tauri IPC Commands, Event Emitters, CLI Entrypoint)           |
+-----------------------------------+-----------------------------------+
                                    | Invokes Use Cases (DTOs)
                                    v
+-----------------------------------------------------------------------+
|                           APPLICATION LAYER                           |
|   (Use Cases / Orchestrators, Agent Loop, Ports / Trait Definitions)  |
+-------------------+-----------------------------------+---------------+
                    | Depends on                        | Implements
                    v                                   | (Dependency Inversion)
+-----------------------------------+   +---------------+---------------+
|           DOMAIN LAYER            |   |      INFRASTRUCTURE LAYER     |
| (Entities, Value Objects, Rules,  |<--| (OS FS Scanner, BLAKE3 Hasher,|
|  Junk Signatures, Domain Errors)  |   |  Trash, SQLite, eay-core SDK) |
+-----------------------------------+   +-------------------------------+
```

---

## 3. Cargo Workspace & Directory Structure

Enforcing a multi-crate **Cargo Workspace** guarantees architectural boundaries at compile time and prevents circular dependencies across layers.

```text
eay-sweep/
├── Cargo.toml                      # Workspace root
├── crates/
│   ├── sweep-domain/               # [LAYER 1] Pure Rust: Entities, Value Objects, Errors
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── entities/
│   │       │   ├── mod.rs
│   │       │   ├── file_node.rs    # File/directory metadata & tree representation
│   │       │   ├── scan_report.rs  # Storage breakdown & duplicate cluster models
│   │       │   └── action_plan.rs  # Structured mutation plan (user or AI Agent)
│   │       ├── value_objects/
│   │       │   ├── mod.rs
│   │       │   ├── byte_size.rs    # Type-safe size arithmetic & human formatting
│   │       │   ├── file_hash.rs    # BLAKE3 hash wrapper (partial & full)
│   │       │   └── risk_level.rs   # Safe, Caution, Critical (system/protected paths)
│   │       ├── services/
│   │       │   └── safety_guard.rs # Business rules: protected OS paths (/System, C:\Windows)
│   │       └── error.rs            # DomainError (thiserror)
│   │
│   ├── sweep-application/          # [LAYER 2] Use Cases, Ports (Traits), Agent Engine
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── ports/              # Outbound interfaces implemented by Infrastructure
│   │       │   ├── mod.rs
│   │       │   ├── fs_scanner.rs   # Trait FileScannerPort
│   │       │   ├── hasher.rs       # Trait ContentHasherPort
│   │       │   ├── cleaner.rs      # Trait FileOperationPort (Trash, Move, Delete)
│   │       │   ├── agent_client.rs # Trait AiAgentPort (connects to eay-core)
│   │       │   └── repository.rs   # Trait HistoryRepoPort (Hash Cache & Audit Log)
│   │       ├── use_cases/
│   │       │   ├── mod.rs
│   │       │   ├── analyze_disk.rs # Directory scanning & size aggregation
│   │       │   ├── find_dupes.rs   # 3-stage pipeline: Size -> Partial Hash -> Full Hash
│   │       │   ├── clean_junk.rs   # Cache & build artifact detection/cleanup
│   │       │   └── agent_task.rs   # Natural language workflow ("organize my Downloads")
│   │       └── dto/                # Data Transfer Objects (Layer boundary contracts)
│   │           └── mod.rs
│   │
│   ├── sweep-infrastructure/       # [LAYER 3] Concrete Adapters & External SDKs
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── fs/
│   │       │   ├── jwalk_scanner.rs# Parallel directory traversal (jwalk + rayon)
│   │       │   ├── blake3_hasher.rs# Fast streaming & memory-mapped hashing
│   │       │   └── os_cleaner.rs   # Cross-platform trash & FS mutations (`trash` crate)
│   │       ├── rules/
│   │       │   └── junk_db.rs      # Signature rule engine (node_modules, target/, caches)
│   │       ├── ai/
│   │       │   └── eay_core_adapter.rs # HTTP/SSE client to eay-core + Tool Calling host
│   │       └── persistence/
│   │           └── sqlite_repo.rs  # SQLite (sqlx) for hash caching & undo history
│   │
│   └── sweep-desktop/              # [LAYER 4] Tauri v2 App (Presentation Layer)
│       ├── Cargo.toml
│       ├── tauri.conf.json
│       └── src/
│           ├── main.rs
│           ├── state.rs            # AppState (Composition Root via Arc<dyn Port>)
│           ├── commands/           # Tauri #[tauri::command] handlers
│           │   ├── mod.rs
│           │   ├── scan_cmd.rs
│           │   ├── clean_cmd.rs
│           │   └── agent_cmd.rs
│           └── events/             # Real-time progress streaming (Tauri IPC Channel)
│               └── progress.rs
│
└── ui/                             # Frontend (React / Svelte / Solid + TypeScript)
```

---

## 4. Layer-by-Layer Breakdown

### Layer 1: `sweep-domain` (Core Business Rules)
* **Allowed Dependencies:** Pure Rust standard library and lightweight value utilities (`serde`, `thiserror`, `chrono`, `uuid`). **Strictly forbidden:** `tokio`, `sqlx`, `tauri`, `reqwest`, or direct `std::fs` mutations.
* **Responsibilities:**
  * Defines core domain models: `FileNode`, `DuplicateGroup`, `JunkItem`, and `ActionPlan`.
  * Enforces hardcoded security invariants via `SafetyGuard` to block operations against critical OS or sensitive user paths (`/`, `C:\Windows`, `/System`, `~/.ssh`, etc.) before touching the filesystem.

### Layer 2: `sweep-application` (Use Cases & Ports)
* **Allowed Dependencies:** `sweep-domain`, `async-trait`, and `tokio` (strictly for async synchronization primitives and cancellation tokens).
* **Responsibilities:**
  * **Ports (Traits):** Defines behavioral contracts. For example, `ContentHasherPort` exposes `async fn hash_partial(&self, path: &Path) -> Result<FileHash, AppError>` without knowing whether BLAKE3, SHA-256, or an in-memory mock backs it during unit tests.
  * **Use Cases:** Orchestrates business workflows. For example, `find_dupes.rs` executes a three-stage filtering funnel:
    1. Group files by identical `ByteSize` (discarding all unique sizes immediately).
    2. Compute `PartialHash` (first 4KB + last 4KB) for remaining size-matched candidates.
    3. Compute `FullHash` exclusively for files whose partial hashes collide.
  * **Agent Orchestrator (`agent_task.rs`):** Accepts a user prompt, sends a sanitized directory summary to `AiAgentPort`, receives a structured `ActionPlan`, validates every step through `SafetyGuard`, and awaits user confirmation before execution.

### Layer 3: `sweep-infrastructure` (Adapters & Heavy Lifting)
* **Allowed Dependencies:** `sweep-domain`, `sweep-application`, `jwalk`, `rayon`, `blake3`, `trash`, `sqlx`, `reqwest`.
* **Responsibilities:**
  * **Parallel Scanning:** Uses `jwalk` and `rayon` to traverse hundreds of thousands of files in seconds, streaming progress updates over bounded channels.
  * **`eay-core` Adapter:** Connects `eay-sweep` to the local or remote `eay-core` daemon. Registers scoped filesystem tools (`list_directory_tree`, `inspect_file_metadata`, `propose_action_plan`) so agents running inside `eay-core` can reason about user storage safely.
  * **SQLite Persistence:** Caches computed file hashes keyed by `(path, mtime, size)` so subsequent scans finish near-instantly, and persists reversible operation logs for **1-Click Undo / Rollback**.

### Layer 4: `sweep-desktop` (Presentation & Composition Root)
* **Allowed Dependencies:** `tauri`, plus all internal workspace crates (`domain`, `application`, `infrastructure`).
* **Responsibilities:**
  * **Composition Root (`state.rs`):** The single place where concrete infrastructure adapters are instantiated and injected into application use cases via `Arc<dyn Port>`.
  * **Thin Controllers:** Handlers inside `commands/` must contain zero business logic. Their sole job is to deserialize IPC payloads, invoke the corresponding use case, stream progress events via `tauri::ipc::Channel`, and map `AppError` into user-friendly error responses.

---

## 5. Dependency Injection Pattern (Composition Root)

Example wiring inside `crates/sweep-desktop/src/state.rs`:

```rust
use std::sync::Arc;
use sweep_application::use_cases::{
    analyze_disk::AnalyzeDiskUseCase,
    find_dupes::FindDuplicatesUseCase,
    agent_task::AgentTaskUseCase,
};
use sweep_infrastructure::{
    fs::{jwalk_scanner::JwalkScanner, blake3_hasher::Blake3Hasher, os_cleaner::OsCleaner},
    ai::eay_core_adapter::EayCoreAdapter,
    persistence::sqlite_repo::SqliteHistoryRepo,
};

pub struct AppState {
    pub analyze_disk: AnalyzeDiskUseCase,
    pub find_dupes: FindDuplicatesUseCase,
    pub agent_task: AgentTaskUseCase,
}

impl AppState {
    pub async fn init(db_url: &str, eay_core_endpoint: &str) -> anyhow::Result<Self> {
        // 1. Instantiate Infrastructure Adapters
        let scanner = Arc::new(JwalkScanner::new());
        let hasher = Arc::new(Blake3Hasher::new());
        let cleaner = Arc::new(OsCleaner::new());
        let repo = Arc::new(SqliteHistoryRepo::connect(db_url).await?);
        let ai_client = Arc::new(EayCoreAdapter::new(eay_core_endpoint));

        // 2. Inject Dependencies into Application Use Cases
        Ok(Self {
            analyze_disk: AnalyzeDiskUseCase::new(scanner.clone()),
            find_dupes: FindDuplicatesUseCase::new(scanner, hasher, repo.clone()),
            agent_task: AgentTaskUseCase::new(ai_client, cleaner, repo),
        })
    }
}
```

---

## 6. Recommended Rust Crate Stack

| Concern | Recommended Crate | Rationale |
| :--- | :--- | :--- |
| **Desktop Shell** | `tauri` (v2) | Lightweight native OS integration with `ipc::Channel` support for streaming scan progress. |
| **Directory Traversal** | `jwalk` + `rayon` | Outperforms standard `walkdir` via parallelized `readdir` workers. |
| **File Hashing** | `blake3` | SIMD-accelerated, multi-threaded cryptographic hashing ideal for large media deduplication. |
| **Safe Deletion** | `trash` | Cross-platform native trash integration (macOS Trash, Windows Recycle Bin, Linux XDG). |
| **Error Handling** | `thiserror` (Libs) & `anyhow` (App) | Strongly typed domain/application errors paired with ergonomic top-level reporting. |
| **Local Storage** | `sqlx` (SQLite) | Compile-time verified SQL queries for persistent hash caching and transactional undo logs. |
