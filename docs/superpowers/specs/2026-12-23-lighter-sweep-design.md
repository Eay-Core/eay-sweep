# Lighter eay-sweep: design

Status: approved 2026-12-23.

## Why
eay-sweep should be light enough to leave open. Measured on v0.3.0 (Windows, release build):

| State | Private memory | Idle CPU (one core) |
|---|---|---|
| No saved data | 215 MB | ~10% |
| With a real 200,000-entry index | 332 MB | ~9% |
| `eayui-minimal` 0.22 (floor) | 229 MB | ~6% |

Causes: the index keeps five strings per entry, is loaded at every launch from an 85 MB JSON file, and is
never released; the pulsing "Ready" dot redraws the window all the time.

## Goals
- Index costs a fraction of today's ~117 MB, is loaded only when used, and is released afterwards.
- No redraw while nothing changes. Background jobs wake the window when they finish.
- eayui 0.22.0 (crates.io): toast queue, windowed table, ellipsis, inspector details, non-blocking dialogs.
- What grew: size change per direct child since an earlier scan.
- Saved scans: the last report shows as soon as a folder is opened, also after a restart.
- Exclusions: folders that are never scanned or cleaned.
- CSV export for largest files and duplicates.
- `Ctrl/Cmd+K` opens the palette.

## Non-goals
The 215-230 MB engine/driver floor (belongs in eayui). Growth of deeper folders than direct children.

## Anti-goals
Losing Trash-first and Undo. Cleaning anything inside, or any parent of, an excluded folder.

## Approaches for the index
1. **Compact arena (picked):** fixed-size nodes plus one shared name buffer, in pre-order. No new dependency;
   paths are rebuilt for the rows shown.
2. SQLite: smallest memory, but a new dependency, slower build, and queries for every keystroke.
3. Keep the structs, only drop duplicate strings: less work, but paths alone remain most of the cost.

## Rules
- Index cap 2,000,000 listed entries. Folder sizes stay correct past the cap.
- One index in memory. Released 60 s after Explorer, the palette and file search are all unused.
- A saved scan younger than 24 h, with no cleanup since, is shown as is; an older one is shown while it rescans.
- The growth baseline is replaced only by a report at least 1 h older than the new scan, so a quick rescan
  does not erase the comparison.
- Damaged or old cache files are ignored, never fatal. The old `file_index.json` is deleted once the new cache is written.
- CSV is UTF-8 with BOM (Excel) and quotes per RFC 4180.
