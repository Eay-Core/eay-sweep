//! Pictures of the app for the landing page (`site/`), drawn from made-up files so nobody's
//! folders end up in public.
//!
//! `SWEEP_SHOT_OUT=/tmp/shots cargo test -p sweep-desktop site_shots -- --ignored`, then
//! `scripts/site-images.sh /tmp/shots`.

use super::*;
use crate::ui_tests::draw;
use crate::worker::ScanRun;
use eayui_core::headless::{HeadlessRenderer, save_png};
use eayui_core::text::TextEngine;
use std::collections::BTreeMap;
use sweep_domain::entities::duplicates::{DuplicateFile, DuplicateGroup, DuplicateReport};
use sweep_domain::entities::file_index::IndexBuilder;
use sweep_domain::entities::scan_report::{
    CategoryStat, JunkCandidate, LanguageStat, ScanReport, SizedPath,
};
use sweep_domain::services::file_kind::{FileCategory, Language};
use sweep_domain::services::junk::JunkKind;

const HOME: &str = "/Users/maya";
const MB: u64 = 1_000_000;

/// Path below the home folder and size in MB.
const FILES: &[(&str, u64)] = &[
    ("Developer/lumen-engine/target/debug/deps.bin", 14_820),
    ("Developer/lumen-engine/target/release/deps.bin", 5_640),
    ("Developer/lumen-engine/assets/scenes.pak", 2_310),
    ("Developer/lumen-engine/src/main.rs", 1),
    ("Developer/lumen-engine/Cargo.lock", 1),
    ("Developer/atlas-web/node_modules/packages.bin", 2_140),
    ("Developer/atlas-web/.next/cache.bin", 960),
    ("Developer/atlas-web/public/media.zip", 410),
    ("Developer/field-notes/build/app.bin", 3_870),
    ("Developer/field-notes/ios/Pods/pods.bin", 1_120),
    ("Developer/field-notes/lib/main.dart", 1),
    ("Developer/tide-api/.venv/lib.bin", 1_730),
    ("Developer/tide-api/data/stations.parquet", 890),
    ("Developer/dotfiles/install.sh", 1),
    ("Developer/scratch.sqlite", 236),
    (
        "Pictures/Photos Library.photoslibrary/originals.bin",
        38_400,
    ),
    ("Pictures/Scans/negatives-2024.tiff", 2_250),
    ("Movies/Kyoto trip 4K.mov", 18_640),
    ("Movies/Harbour timelapse.mov", 9_270),
    ("Movies/Interview take 2.mp4", 4_180),
    ("Library/Developer/Xcode/DerivedData/build.bin", 12_930),
    ("Library/Caches/Homebrew/bottles.bin", 1_840),
    ("Library/Application Support/apps.bin", 11_260),
    (".ollama/models/blobs.bin", 13_700),
    (".cargo/registry/crates.bin", 3_460),
    (".npm/_cacache.bin", 2_780),
    ("Downloads/ubuntu-26.04-desktop-arm64.iso", 5_930),
    ("Downloads/Kyoto trip 4K.mov", 18_640),
    ("Downloads/survey-export.zip", 1_290),
    ("Downloads/FieldKit-3.2.dmg", 640),
    ("Documents/Archive 2023.zip", 3_310),
    ("Documents/Contracts/lease.pdf", 12),
    ("Music/Sessions/demo-mix.wav", 1_470),
    ("Desktop/Harbour timelapse.mov", 9_270),
];

const JUNK: &[(&str, JunkKind, u64)] = &[
    (
        "Developer/lumen-engine/target",
        JunkKind::RustTarget,
        20_460,
    ),
    (
        "Library/Developer/Xcode/DerivedData",
        JunkKind::XcodeDerivedData,
        12_930,
    ),
    ("Developer/field-notes/build", JunkKind::DartBuild, 3_870),
    (".cargo/registry", JunkKind::CargoRegistry, 3_460),
    (".npm", JunkKind::NpmCache, 2_780),
    (
        "Developer/atlas-web/node_modules",
        JunkKind::NodeModules,
        2_140,
    ),
    ("Library/Caches/Homebrew", JunkKind::HomebrewCache, 1_840),
    ("Developer/tide-api/.venv", JunkKind::PythonVenv, 1_730),
    ("Developer/field-notes/ios/Pods", JunkKind::CocoaPods, 1_120),
    ("Developer/atlas-web/.next", JunkKind::JsBuildCache, 960),
];

fn at(rel: &str) -> PathBuf {
    Path::new(HOME).join(rel)
}

/// Some day in the last months, always the same for a name.
fn modified(name: &str) -> i64 {
    let days = name.bytes().map(i64::from).sum::<i64>() % 140;
    chrono::Utc::now().timestamp() - days * 86_400
}

/// Adds `files`, grouped by their first folder, to the open folder of `b`.
fn index(b: &mut IndexBuilder, files: &[(&str, u64)]) {
    let mut dirs: BTreeMap<&str, Vec<(&str, u64)>> = BTreeMap::new();
    for (path, mb) in files {
        match path.split_once('/') {
            Some((dir, rest)) => dirs.entry(dir).or_default().push((rest, *mb)),
            None => b.push_file(Some(path), mb * MB, modified(path)),
        }
    }
    for (dir, files) in dirs {
        b.begin_dir(Some(dir), modified(dir));
        index(b, &files);
        b.end_dir();
    }
}

fn report() -> ScanReport {
    let mut tops: BTreeMap<&str, u64> = BTreeMap::new();
    for (path, mb) in FILES {
        *tops.entry(path.split('/').next().unwrap()).or_default() += mb * MB;
    }
    let mut children: Vec<SizedPath> = tops
        .into_iter()
        .map(|(name, bytes)| SizedPath {
            path: at(name),
            bytes,
            is_file: false,
        })
        .collect();
    children.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    let total: u64 = children.iter().map(|c| c.bytes).sum();
    let mut categories: Vec<CategoryStat> = [
        (FileCategory::Video, 60_000, 214),
        (FileCategory::Images, 40_650, 18_902),
        (FileCategory::Archives, 9_300, 361),
        (FileCategory::DiskImages, 6_570, 7),
        (FileCategory::Code, 3_120, 96_440),
        (FileCategory::Audio, 1_470, 88),
    ]
    .map(|(category, mb, files)| CategoryStat {
        category,
        bytes: mb * MB,
        files,
    })
    .into();
    let known: u64 = categories.iter().map(|c| c.bytes).sum();
    categories.insert(
        0,
        CategoryStat {
            category: FileCategory::Other,
            bytes: total - known,
            files: 191_377,
        },
    );
    ScanReport {
        root: HOME.into(),
        total_bytes: total,
        file_count: 307_389,
        dir_count: 41_206,
        children,
        junk: JUNK
            .iter()
            .map(|(path, kind, mb)| JunkCandidate {
                path: at(path),
                kind: *kind,
                bytes: mb * MB,
            })
            .collect(),
        categories,
        languages: [
            (Language::Rust, 1_204),
            (Language::TypeScript, 861),
            (Language::Dart, 412),
            (Language::Python, 187),
        ]
        .map(|(language, files)| LanguageStat {
            language,
            bytes: files * 6_000,
            files,
        })
        .into(),
        ..Default::default()
    }
}

fn duplicates() -> DuplicateReport {
    let group = |mb: u64, paths: &[&str]| DuplicateGroup {
        size: mb * MB,
        files: paths
            .iter()
            .map(|p| DuplicateFile {
                path: at(p),
                modified_unix: modified(p),
            })
            .collect(),
    };
    DuplicateReport {
        root: HOME.into(),
        groups: vec![
            group(
                18_640,
                &["Movies/Kyoto trip 4K.mov", "Downloads/Kyoto trip 4K.mov"],
            ),
            group(
                9_270,
                &[
                    "Movies/Harbour timelapse.mov",
                    "Desktop/Harbour timelapse.mov",
                ],
            ),
            group(
                640,
                &[
                    "Downloads/FieldKit-3.2.dmg",
                    "Downloads/FieldKit-3.2 (1).dmg",
                    "Desktop/FieldKit-3.2.dmg",
                ],
            ),
        ],
        files_compared: 8_412,
        min_size: MB,
    }
}

/// The app with a made-up scan open.
fn demo() -> SweepApp {
    let mut app = SweepApp::new();
    app.root = HOME.into();
    app.roots = ["", "Downloads", "Documents", "Developer"].map(at).into();
    app.drives = vec![Drive {
        label: "Macintosh HD".into(),
        mount: "/".into(),
        total: 494_000 * MB,
        available: 61_300 * MB,
        removable: false,
    }];
    let dups = duplicates();
    app.dup_selected = smart_select(&dups.groups, KeepRule::Oldest)
        .into_iter()
        .collect();
    app.selected = JUNK.iter().take(4).map(|(path, ..)| at(path)).collect();
    let report = report();
    let entries = report.file_count + report.dir_count;
    let mut files = IndexBuilder::new(HOME.into(), 10_000);
    index(&mut files, FILES);
    app.worker.put(
        report,
        ScanRun {
            entries,
            elapsed: Duration::from_millis(6_400),
            avg_rate: entries as f64 / 6.4,
            peak_rate: 81_300.0,
            speed: vec![],
            folders: vec![],
        },
        files.finish(),
        dups,
    );
    app.explorer_dir = at("Developer");
    app.explorer_selected = Some(at("Developer/lumen-engine"));
    app
}

#[test]
#[ignore = "needs a GPU, writes images"]
fn site_shots() {
    let out = PathBuf::from(std::env::var_os("SWEEP_SHOT_OUT").expect("set SWEEP_SHOT_OUT"));
    let (w, h) = (2560, 1760);
    let mut app = demo();
    let mut gpu = HeadlessRenderer::new(w, h, 2.0).unwrap();
    let mut text = TextEngine::new();
    for (theme, dark) in [("dark", true), ("light", false)] {
        app.dark_mode = dark;
        app.theme = brand_theme(dark);
        for (name, page) in [
            ("overview", PAGE_OVERVIEW),
            ("explorer", PAGE_EXPLORER),
            ("junk", PAGE_JUNK),
            ("duplicates", PAGE_DUPLICATES),
            ("backup", PAGE_BACKUP),
        ] {
            app.page = page;
            let pixels = draw(&mut app, &mut gpu, &mut text, false);
            save_png(&out.join(format!("{name}-{theme}.png")), w, h, &pixels).unwrap();
        }
    }
    app.dark_mode = true;
    app.theme = brand_theme(true);
    app.palette_open = true;
    app.palette_query = "ext:mov >1gb".into();
    let pixels = draw(&mut app, &mut gpu, &mut text, false);
    save_png(&out.join("search-dark.png"), w, h, &pixels).unwrap();
}
