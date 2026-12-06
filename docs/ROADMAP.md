# `eay-sweep` — Feature Breakdown & Product Roadmap

This document outlines the core feature pillars and phased release roadmap for **`eay-sweep`**, a desktop storage manager, junk/cache cleaner, file deduplicator, and AI-powered file organizer connected to **`eay-core`**.

---

## Core Feature Pillars

### 1. Storage Analyzer & File Explorer
* **High-Speed Disk Scanner:** Parallel directory traversal powered by `jwalk` and `rayon`, indexing hundreds of thousands of files in seconds.
* **Interactive Storage Map:** Visual breakdown of directory and file sizes (Treemap / Sunburst) to immediately spot space hogs.
* **Smart File Filtering:** Rapid filtering by file size (`> 1GB`), staleness (files untouched for `> 6 months`), and media/archive types.

### 2. Intelligent Cleaner & Deduplicator
* **Developer & System Junk Signatures:** Automated detection of safe-to-clean caches and build artifacts (`node_modules`, Rust `target/`, Python `__pycache__`, Xcode DerivedData, and browser/app caches).
* **3-Stage File Deduplicator:** Content-based duplicate detection pipeline (`Exact Byte Size` -> `Partial Hash (BLAKE3 8KB)` -> `Full BLAKE3 Hash`) backed by persistent SQLite hash caching.
* **Safety-First Execution:** Every deletion defaults to native OS Trash (`trash` crate) with a hardcoded blocklist protecting critical OS directories.

### 3. AI Storage Agent (`eay-core` Powered)
* **Natural Language File Organization:** Execute plain-English instructions such as *"Organize my Downloads folder by document category and year"* or *"Find all old installers larger than 500MB"*.
* **Dry-Run Action Plan & Diff Preview:** The agent never mutates files directly; instead, it produces a structured `ActionPlan` for user review and approval prior to execution.
* **1-Click Transactional Rollback:** Every executed AI action (move, rename, archive) is logged in SQLite for instant single-click reversal.
* **MCP Server Mode:** Exposes `eay-sweep` capabilities as a local MCP server so `eay-core` and `eay-workspace` can orchestrate storage housekeeping directly.

---

## Phased Development Roadmap

### Phase 1: Foundation & Core Engine (MVP)
* **Goal:** Deliver a stable desktop application for fast disk analysis and safe manual cleanup.
* **Deliverables:**
  * Cargo Workspace setup (`sweep-domain`, `sweep-application`, `sweep-infrastructure`, `sweep-desktop` with Tauri v2).
  * Parallel directory scanner (`jwalk`) with real-time progress streaming to the UI.
  * `SafetyGuard` domain validation and `OsCleaner` (move-to-trash).
  * Core UI: Storage Tree View, Top Largest Files, and Quick Junk Cleaner.

### Phase 2: Deduplication & Persistence Layer
* **Goal:** Enable ultra-fast content deduplication and near-instant rescans.
* **Deliverables:**
  * SQLite (`sqlx`) integration for `(path, mtime, size)` hash caching and transactional audit logs.
  * 3-stage `FindDuplicatesUseCase` powered by BLAKE3.
  * **Smart Select** for duplicate clusters (automatically retain oldest/newest copy or files inside organized folders, marking redundant copies for cleanup).
  * **1-Click Undo / Rollback** from the execution history view.

### Phase 3: AI Agent & `eay-core` Integration
* **Goal:** Introduce AI-driven file organization connected to the broader EAY ecosystem.
* **Deliverables:**
  * `EayCoreAdapter` implementation (HTTP/SSE client to the `eay-core` daemon).
  * `ActionPlan` schema + UI **Dry-Run Preview** (`Before -> After` visual diff).
  * Scoped local tools for the agent (`sweep_scan_summary`, `sweep_find_junk`, `sweep_find_duplicates`, `sweep_inspect_metadata`, `sweep_propose_action_plan`).
  * Lightweight metadata extraction (photo EXIF dates, PDF titles/headers) for smarter file categorization.

### Phase 4: Ecosystem & Automation (Post-MVP)
* **Goal:** Background storage maintenance and seamless integration with `eay-workspace`.
* **Deliverables:**
  * **Folder Watchers & Scheduled Sweeps:** Automated rules (e.g., move `.dmg`/`.exe` installers in `Downloads` older than 30 days to Trash).
  * **Git-Aware Developer Cleaner:** Detect dormant Git repositories and offer to purge heavy build directories (`target/`, `node_modules/`) while preserving source code.
  * **MCP Server Exposure:** Allow `eay-workspace` to invoke `eay-sweep` tools via MCP during project housekeeping workflows.
