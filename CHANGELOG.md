# Changelog

All notable changes to eay-sweep are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- AI plan requests name the app (`x-eay-app`), so eay-core can report usage per app.

### Fixed

- **Install & Restart on macOS** opened the old version again, without an error, when the app was started from the Downloads folder. It now says to move the app to Applications first, and removes the old version only once the new one is in place.

## [0.4.0] - 2026-12-23

### Added

- **What changed:** the Overview shows which folders grew or shrank since an earlier scan. Click one to open it.
- **Saved scans:** the last report of a folder is shown right away when you open it, and refreshed when it is over a day old or files were cleaned since.
- **Excluded folders** (Preferences, or **Exclude folder** in the Explorer): never scanned, listed or cleaned. The MCP server follows the same list.
- **Export CSV** on the Largest files and Duplicates pages.
- **Largest files table:** sort by name, size or date, select all, and Shift-click a box to pick a range.

### Changed

- **Much less memory:** the file index takes about 40 bytes per file instead of hundreds, is loaded only when a page needs it, and is freed a minute after. It now lists up to 2,000,000 items instead of 200,000. The first start removes the index file of older versions and lists files again when needed.
- **No CPU use while idle:** the window is only redrawn when something changes.
- File search is spread over the processor cores.
- Upgraded `eayui` from `0.21.0` to `0.22.0`. Notifications queue up instead of replacing each other, and long names end in `…`.

### Fixed

- `Cmd/Ctrl+K` opens the search, and you can type at once.
- Choosing a folder no longer freezes the window.
- The Overview header used other units than the rest of the page, so one folder could read 125 MB and 131 MB.
- A deep folder path no longer spills out of the top bar, and short lists no longer cut off their last row.

## [0.3.0] - 2026-12-21

### Added

- **Duplicate hash cache:** file hashes are remembered in `hash_cache.json` (keyed by path, size and modified time), so searching the same folder again only reads files that changed.
- **Photo dates for AI Organize:** the file list sent to `eay-core` now includes each file's modified date and, for photos, the EXIF capture date. The MCP `sweep_inspect_metadata` tool returns `photo_taken` too.
- **Redesigned Overview header:** a space hero with the size in readable units (KB/MB/GB/TB instead of always MB), a colour bar of file types with legend, and the folder's share of its drive; a reclaimable-junk card with a direct **Review junk** button; Files and Folders tiles with averages.
- **Last scan stats stay visible:** after a scan finishes, the Overview keeps its duration, peak and average speed, entry count and the speed curve.
- **Rules auto-check is remembered** across launches and shows a notification when new files match a rule. It stays a read-only dry run.

### Fixed

- **Buttons that did nothing:** the rule-delete and backup-target button ranges overlapped 36 other actions, so every Backup control (Add target, Use, mode, compress, target type, Backup), Explorer actions, update checks, Preferences toggles and **Undo** in History were routed to the wrong handler. Each indexed action now owns its own ID block, and a test fails if two blocks ever overlap again.
- **Updater:** **Download update** and **Install & Restart** were among the swallowed buttons and work again; on Windows the `curl`/`certutil` helpers no longer flash a console window during update checks and downloads.
- **Backup setup is easier to find:** with no target yet, **Set up backup storage** opens at the top of the Backup page; Local/Drive targets get a **Choose folder…** picker; secret keys and passwords are masked; deleting the active target falls back to the next one.
- **Explorer Up / breadcrumb navigation:** clicking **Up (`↑`)** or a breadcrumb above the currently indexed root now switches root and starts indexing that parent folder instead of showing an empty folder.
- **Backups made in the same second no longer overwrite each other** on local and external drive targets.
- Rules, preferences, backup targets, backup history and the search index are now saved atomically (temp file + rename), like the cleanup history, so a crash can't leave a half-written file.

### Changed

- Split the desktop app's action handler, action IDs, sidebar/navbar and command palette into their own modules (no behaviour change).

## [0.2.1] - 2026-12-21

### Added

- **Preferences page:** configure notifications when scans or cleanups complete, toast auto-close duration (`4s` / `6s` / `10s` / `Manual`), automatic update checks on launch, and theme switching (persisted in `preferences.json`).
- **Live scan telemetry:** symmetrical scan cockpit with `BorderBeam`, centered `PulseRings` beacon, and 4 balanced cards for **Current speed**, **Peak speed**, **Average speed**, and **Elapsed**.
- **macOS Developer ID signing & notarization:** release workflow now signs with the `Eay-Core` org Apple Developer ID certificate, notarizes via `notarytool`, and staples `eay-sweep.app` so Full Disk Access persists across updates.

### Changed

- **Fullscreen Overview layout:** responsive treemap and chart heights scale with viewport size, `Biggest items` shows up to 12 rows on tall screens, and cards stretch evenly with zero awkward empty gaps.
- **Junk expanded folder drawer:** clicking **Show folders** now opens a clean inset drawer with hairline divider, chevron toggle, folder icons, right-aligned size badges, and per-folder **Reveal** buttons.
- **Ambient canvas gradient:** refined diagonal canvas gradient with balanced radial glow in both Dark and Light modes.
- **Explorer Inspector labels:** now platform-aware (`Show in Explorer` on Windows, `Reveal in Finder` on macOS, `Show in Files` on Linux).

### Fixed

- **Windows live Temp cleanup:** cleaning `AppData\Local\Temp` or `Windows\Temp` now moves individual unlocked entries to the Recycle Bin and skips in-use files instead of failing the entire folder (`0x80270028`).
- **Windows Explorer actions:** `reveal_in_file_manager`, `open_path`, and `copy_to_clipboard` now spawn non-blocking with `CREATE_NO_WINDOW` and handle `explorer.exe`'s exit code `1` quirk cleanly.
- **Toast notifications:** solid opaque background so text behind toasts never bleeds through, plus automatic dismissal after the configured delay.
- **AI Organize (`eay-core` client):** retries transient `502`/`503`/`504` gateway errors once, decodes `Transfer-Encoding: chunked` responses, surfaces detailed upstream error messages, and caps top-level file listing at 80 entries for faster responses.

## [0.2.0] - 2026-12-20

### Added

- **Global File Search (`Cmd+K`):** searches indexed files and folders alongside pages and commands, with filter syntax (`ext:dmg`, `*.pdf`, `>100mb`, `<5kb`, `is:dir`, `is:file`), keyboard navigation, and inline **Reveal** / **Copy path** quick actions.
- **Storage Explorer:** new Explorer page with breadcrumb drill-down, live search, size/name/modified sorting, recursive size bars, keyboard navigation (`↑↓` / `Enter`), and a right-side Inspector with Open, Reveal, Copy path, Scan from here, and Move to Trash actions.
- **In-app Auto-Updater:** checks GitHub Releases on startup (and manually from the sidebar footer), downloads the platform installer/archive with SHA-256 checksum verification (`SHA256SUMS.txt`), and launches the upgrade automatically on Windows, macOS, and Linux.
- **Drives:** every mounted drive or partition is listed in the sidebar and at the top of the Overview, with used and free space. Click one to scan it. This covers `C:`, `D:` and the rest on Windows, the startup disk and `/Volumes/*` on macOS, and `/`, `/home` and media/mnt mounts on Linux.
- **Smart File Filter:** the Largest files page can filter files by text query (searching all sizes once indexed) as well as size (≥ 100 MB, ≥ 1 GB), age (not modified for 6+ months or 1+ year), and type.
- **Windows installer:** the release now includes `windows-x64-setup.exe` with silent in-app upgrade support (`/SILENT /CLOSEAPPLICATIONS /RESTARTAPPLICATIONS`), version metadata, Start Menu shortcut, and per-user install without an admin prompt.
- **Expanded workspace tools:** Git repos cleaner, Dev & AI caches, Clutter sweep, Uninstaller, Processes & Ports monitor, AI Organize (`ActionPlan`), Rules & MCP (`eay-sweep-mcp`), and interactive GPU Storage Map.

### Changed

- Upgraded `eayui` from `0.13.1` to `0.21.0` from crates.io with typed `Message`/`Action` events.
- App icon & macOS Dock icon now use the clean mark-only EAY hexagon (`eay-sweep-mark-256.png` / updated `eay-sweep.icns`), including when run directly via `cargo run`.
- Persistent in-memory `FileIndex` snapshot (`file_index.json`) loads on startup for instant search.
- **Windows Trash page:** now reads the Recycle Bin of every drive through the Windows API and lists each item by its original path.

### Fixed

- Avoided spawning duplicate overlapping disk indexers during scans, skipped virtual/system mounts (`/dev`, `/proc`, `/sys`, `/System/Volumes`, `/Volumes`) in both scanner and indexer, and added a **Cancel all** button in the sidebar when multiple jobs are running.

## [0.1.1] - 2026-12-12

### Added

- **CI:** every pull request and every push to `main` runs format, clippy and tests on macOS, Windows and Linux.
- **Automated releases:** pushing a `v*` tag checks the tag against the Cargo version and the CHANGELOG, runs CI, then builds macOS, Windows and Linux packages and publishes a GitHub Release with notes from this file and SHA-256 checksums.

### Fixed

- **Windows:** release builds no longer open a console window behind the app.

## [0.1.0] - 2026-12-12

First release: MVP Phase 1, a desktop storage manager built on eayui.

### Added

- **Overview:** shows where the space in a folder goes, with file types and languages. Click a folder to open it, and use the breadcrumb to go back up.
- **Largest files:** lists the biggest individual files in the selected folder.
- **Junk:** finds 25 kinds of rebuildable clutter (for example `node_modules`, `target`, Python venvs, framework build caches, and npm/pip/Go/Gradle/Cargo caches), grouped by kind and ready to select.
- **Duplicates:** finds identical files by BLAKE3 hash. Smart Select keeps the newest or oldest copy in each group.
- **Trash:** shows the size and contents of the Trash, with a confirmed, permanent Empty Trash.
- **History & Undo:** every cleanup is recorded and can be restored in one click.
- **Locations:** quick access to Home, Downloads, Documents and Developer, or pick any other folder.
- **Background scans:** each folder is scanned in the background and cached, so switching pages or folders never blocks.
- **Windows support:** Recycle Bin for cleaning, Undo and Empty Trash, history in `%APPDATA%`, and home folder from `USERPROFILE`.
- **macOS app bundle:** `scripts/bundle-macos.sh` builds `eay-sweep.app`. You can grant it Full Disk Access, and the app guides you to that setting when a folder can't be read.

### Safety

- eay-sweep only reads until you confirm. Cleaning moves items to the OS Trash and never deletes them directly.
- System folders (`/System`, `/usr`, `C:\Windows`, `Program Files`, `ProgramData`, and others) and credential folders (`.ssh`, `.gnupg`, `.aws`, `.kube`, Keychains) are refused. The check ignores letter case and handles both path separators and any drive letter.
- Undo never overwrites a file that already exists at the original path.

### Known limitations

- Windows support compiles but has not been tested on a real machine yet. The Trash page only reads the system drive's Recycle Bin.
- Junk detection doesn't yet know Windows-specific cache locations under `%LOCALAPPDATA%`.
- There is no Windows installer yet. Building from source needs the `eayui` repository checked out next to this one.

[Unreleased]: https://github.com/Eay-Core/eay-sweep/compare/v0.4.0...HEAD
[0.4.0]: https://github.com/Eay-Core/eay-sweep/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Eay-Core/eay-sweep/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/Eay-Core/eay-sweep/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Eay-Core/eay-sweep/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/Eay-Core/eay-sweep/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Eay-Core/eay-sweep/releases/tag/v0.1.0
