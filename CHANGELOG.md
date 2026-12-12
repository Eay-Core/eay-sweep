# Changelog

All notable changes to eay-sweep are documented here.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **Drives:** every mounted drive or partition is listed in the sidebar and at the top of the Overview, with used and free space. Click one to scan it. This covers `C:`, `D:` and the rest on Windows, the startup disk and `/Volumes/*` on macOS, and `/`, `/home` and media/mnt mounts on Linux.
- **Smart File Filter:** the Largest files page can filter files of 10 MB or more by size (≥ 100 MB, ≥ 1 GB), by age (not modified for 6+ months or 1+ year) and by type (installers & disk images, archives, video, audio, images, documents). Pick matches and move them to the Trash, with Undo in History. Use it to find, for example, installers in Downloads that nobody has opened for a year.
- **Windows installer:** the release now includes `windows-x64-setup.exe`. It installs per user without an admin prompt, adds a Start Menu shortcut (desktop shortcut optional) and registers an uninstaller under Apps & features. The portable zip is still published.

### Changed

- **Windows Trash page:** now reads the Recycle Bin of every drive through the Windows API and lists each item by its original path, instead of scanning `C:\$Recycle.Bin`. Emptying the Trash refreshes every cached folder report.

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

[Unreleased]: https://github.com/Eay-Core/eay-sweep/compare/v0.1.1...HEAD
[0.1.1]: https://github.com/Eay-Core/eay-sweep/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Eay-Core/eay-sweep/releases/tag/v0.1.0
