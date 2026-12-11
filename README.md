# `eay-sweep`

Desktop storage manager, junk/cache cleaner, file deduplicator, and AI-powered file organizer built in Rust and integrated into the **`eay-core`** ecosystem.

## Documentation
- [Architecture Blueprint](docs/ARCHITECTURE.md)
- [Product Roadmap](docs/ROADMAP.md)
- [AI Agent Tools & ActionPlan Schema](docs/AGENT_TOOLS.md)

## Quick Start
The desktop UI uses [`eayui`](https://github.com/Eay-Core/eayui) via local path deps, so clone it next to this repo (`../eayui`).

```bash
cargo test --workspace
cargo run -p sweep-desktop              # pick a folder in the header, then Scan
cargo run -p sweep-desktop -- ~/Developer  # scan a folder right away
```

### macOS app bundle
macOS only lets proper `.app` bundles have Full Disk Access (needed to see the Trash, Mail, etc.):

```bash
./scripts/bundle-macos.sh           # builds target/release/eay-sweep.app
open target/release/eay-sweep.app
```

Then add it under System Settings > Privacy & Security > Full Disk Access with **+**
(or drag the app into the list) and restart it.

Phase 1 is read-only until you confirm: junk folders (`node_modules`, Rust `target/`, Python/Gradle/JS build caches, Xcode DerivedData) only go to the OS Trash after a confirmation dialog, and every path is re-checked by `SafetyGuard`.
