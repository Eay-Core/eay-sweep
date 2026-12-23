# Lighter eay-sweep Implementation Plan

**Goal:** Cut index memory and idle CPU, move to eayui 0.22, add growth, saved scans, exclusions and CSV export.

**Architecture:** Domain types stay pure (`FileIndex`, `Exclusions`, `SavedScan`, CSV). Infrastructure owns files on
disk. The desktop worker owns job lifetime, wakes the window, and is the one gate for exclusions before any cleanup.

**Spec:** docs/superpowers/specs/2026-12-23-lighter-sweep-design.md

## Global Constraints
- eayui-core / eayui-components `0.22.0` from crates.io; no path dependency.
- CI: `cargo fmt -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`.

## Review Focus
- Excluding a folder, then trashing its parent: refused.
- Truncated or bit-flipped index cache: ignored, no panic, rebuilt.
- File names that are not valid Unicode: never resolve to another file.
- Trashing a folder: ancestors' sizes in the index shrink and stay shrunk after a reload.
- Names with commas, quotes and newlines in CSV.

## Tasks
- [ ] **1 Compact index** - `sweep-domain/entities/file_index.rs`: `IndexBuilder::{new, push_file, begin_dir, end_dir, finish}`,
  `FileIndex::{search, search_files, children_of, entry, without_paths, len, heap_bytes, nodes/names for storage, from_parts}`.
  `sweep-infrastructure/index_store.rs`: `IndexStore::{new(dir), save(&FileIndex), load_covering(&Path) -> Option<FileIndex>}`.
  Tests: search order, multi-component terms, children, pruning sizes, round trip, corrupt input.
- [ ] **2 eayui 0.22** - version bump, fix breaks, `on_key_char("k")`, dialogs through `AppHandle`, drop `rfd`.
- [ ] **3 Idle redraw** - `Worker::set_waker`, `Worker::spawn`; steady status dots; a one-minute tick for relative times and rule checks.
- [ ] **4 On-demand index** - `Worker::set_index_in_use(bool, &Path)`; cached query results in the app.
- [ ] **5 Saved scans and growth** - `sweep-domain/entities/saved_scan.rs`: `SavedScan`, `ScanBaseline`, `growth(..) -> Vec<SizeChange>`;
  `sweep-infrastructure/scan_store.rs`; Overview card "What changed".
- [ ] **6 Exclusions** - `sweep-domain/value_objects/exclusions.rs`: `Exclusions::{contains, blocks}`; every scanner; worker gate; Preferences and Explorer UI; MCP.
- [ ] **7 CSV** - `sweep-application/use_cases/export_csv.rs`; buttons on Largest files and Duplicates.
- [ ] **8 UI** - `ToastManager`, `DataTable::indexed` for filtered files, `DescriptionList` inspector, `max_lines` ellipsis.
- [ ] **9 Verify** - fmt, clippy, tests, same measurement as the spec, look at the app, changelog and README.
