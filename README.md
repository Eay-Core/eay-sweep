<p align="center"><img src="assets/eay-sweep-256.png" width="128" height="128" alt="eay-sweep icon"></p>

# `eay-sweep`

Desktop storage manager, junk/cache cleaner, file deduplicator, and AI-powered file organizer built in Rust and integrated into the **`eay-core`** ecosystem.

## Documentation
- [Architecture Blueprint](docs/ARCHITECTURE.md)
- [Product Roadmap](docs/ROADMAP.md)
- [AI Agent Tools & ActionPlan Schema](docs/AGENT_TOOLS.md)

## Quick Start
The desktop UI uses [`eayui`](https://github.com/Eay-Core/eayui) from crates.io.

```bash
cargo test --workspace
cargo run -p sweep-desktop              # pick a folder in the header, then Scan
cargo run -p sweep-desktop -- ~/Developer  # open a folder right away
```

### macOS app bundle
macOS only lets proper `.app` bundles have Full Disk Access (needed to see the Trash, Mail, etc.):

```bash
./scripts/bundle-macos.sh           # builds target/release/eay-sweep.app
open target/release/eay-sweep.app
```

Then add it under System Settings > Privacy & Security > Full Disk Access with **+**
(or drag the app into the list) and restart it.

Without an "Apple Development" certificate in your keychain the bundle is signed ad-hoc, and macOS
drops the access on every rebuild although the switch stays on. Remove the app from the list and add it again.

Phase 1 is read-only until you confirm: junk folders (`node_modules`, Rust `target/`, Python/Gradle/JS build caches, Xcode DerivedData, app caches on macOS) only go to the OS Trash after a confirmation dialog, and every path is re-checked by `SafetyGuard`.

**Duplicates** compares files of 1 MB or more in three stages (size, first 8 KB, full BLAKE3 hash) and skips dependency/build folders, `.git` and hard links. Hashes are cached in `hash_cache.json` next to the history, so a rescan only reads changed files. Smart Select keeps the oldest or newest copy; the last copy of a file can never be selected.

**History & Undo** records every cleanup in `~/Library/Application Support/eay-sweep/history.json` (`%APPDATA%` on Windows, XDG data dir elsewhere) together with where each item landed in the Trash. Undo moves items back to their original path and never overwrites; it stops working once the Trash is emptied.

**Smart File Filter** (Largest files page) lists files of 10 MB or more, narrowed by size, age (last modified) and type, for example installers untouched for a year. Matches can be moved to the Trash and undone from History.

**What changed** (Overview) compares a folder with an earlier scan. Reports are kept in `scans/` next to the history, so a folder you scanned before opens at once.

**Excluded folders** (Preferences) are never scanned, listed or cleaned, also by the MCP server. The list is `exclusions.json` next to the history.

**Drives** lists every mounted drive with its free space (sidebar, and Overview when there is more than one); click one to scan it.

**Drag and drop:** drop a folder on the window to scan it, or drag a row out of the Explorer to copy it to another app.

**Shortcuts:** `Cmd/Ctrl+K` search, `Cmd/Ctrl+R` scan again, `Cmd/Ctrl+O` choose a folder.

### Windows installer
[packaging/windows/eay-sweep.iss](packaging/windows/eay-sweep.iss) is an Inno Setup script. The release workflow builds it into `eay-sweep-vX.Y.Z-windows-x64-setup.exe`. To build it locally on Windows: `cargo build --release -p sweep-desktop`, then `iscc packaging\windows\eay-sweep.iss`.

## Releasing
1. Bump `version` under `[workspace.package]` in `Cargo.toml`, then run `cargo check` to update `Cargo.lock`.
2. Rename `## [Unreleased]` in `CHANGELOG.md` to `## [x.y.z] - YYYY-MM-DD` and update the links at the bottom.
3. Merge to `main`, then tag it: `git tag vx.y.z && git push origin vx.y.z`.

The [Release workflow](.github/workflows/release.yml) checks that the tag, `Cargo.toml` and `CHANGELOG.md` agree, runs CI, then builds macOS (arm64), Windows (x64 installer and portable zip) and Linux (x64) packages. It publishes them as a GitHub Release with the changelog section as release notes and a `SHA256SUMS.txt` file. Tags with a hyphen (`v0.2.0-rc.1`) become prereleases.
To test packaging without publishing, run the Release workflow by hand on a branch (Actions > Release > Run workflow). The packages appear as workflow artifacts.
