use serde::{Deserialize, Serialize};
use std::path::Path;

/// Category of a regenerable cache / build-artifact directory that is safe to clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JunkKind {
    // Per-project dependencies and build output.
    NodeModules,
    RustTarget,
    ComposerVendor,
    DartBuild,
    CocoaPods,
    SwiftBuild,
    GradleBuild,
    ElixirBuild,
    PythonVenv,
    PythonCache,
    JsBuildCache,
    XcodeDerivedData,
    OtherBuild,
    // Global package-manager caches (re-downloaded on demand).
    NpmCache,
    YarnCache,
    PnpmStore,
    PipCache,
    GoCache,
    GradleCache,
    MavenRepo,
    CargoRegistry,
    PubCache,
    ComposerCache,
    HomebrewCache,
    CocoaPodsCache,
    /// `~/Library/Caches/<app>` on macOS.
    AppCache,
    WindowsTemp,
    WindowsCrashDumps,
    /// GPU, code and page caches of browsers and Electron apps, on every system.
    WindowsBrowserCache,
}

impl JunkKind {
    /// Every kind, in display order.
    pub const ALL: [JunkKind; 29] = [
        JunkKind::NodeModules,
        JunkKind::RustTarget,
        JunkKind::ComposerVendor,
        JunkKind::DartBuild,
        JunkKind::CocoaPods,
        JunkKind::SwiftBuild,
        JunkKind::GradleBuild,
        JunkKind::ElixirBuild,
        JunkKind::PythonVenv,
        JunkKind::PythonCache,
        JunkKind::JsBuildCache,
        JunkKind::XcodeDerivedData,
        JunkKind::OtherBuild,
        JunkKind::NpmCache,
        JunkKind::YarnCache,
        JunkKind::PnpmStore,
        JunkKind::PipCache,
        JunkKind::GoCache,
        JunkKind::GradleCache,
        JunkKind::MavenRepo,
        JunkKind::CargoRegistry,
        JunkKind::PubCache,
        JunkKind::ComposerCache,
        JunkKind::HomebrewCache,
        JunkKind::CocoaPodsCache,
        JunkKind::AppCache,
        JunkKind::WindowsTemp,
        JunkKind::WindowsCrashDumps,
        JunkKind::WindowsBrowserCache,
    ];

    /// Short human-readable label for UI and plan reasons.
    pub fn label(self) -> &'static str {
        match self {
            Self::NodeModules => "node_modules",
            Self::RustTarget => "Rust target/",
            Self::ComposerVendor => "Composer vendor/",
            Self::DartBuild => "Dart / Flutter build",
            Self::CocoaPods => "CocoaPods Pods/",
            Self::SwiftBuild => "Swift .build/",
            Self::GradleBuild => "Gradle build",
            Self::ElixirBuild => "Elixir _build / deps",
            Self::PythonVenv => "Python virtualenv",
            Self::PythonCache => "Python cache",
            Self::JsBuildCache => "JS build cache",
            Self::XcodeDerivedData => "Xcode DerivedData",
            Self::OtherBuild => "Other build output",
            Self::NpmCache => "npm cache",
            Self::YarnCache => "Yarn cache",
            Self::PnpmStore => "pnpm store",
            Self::PipCache => "pip cache",
            Self::GoCache => "Go build & module cache",
            Self::GradleCache => "Gradle caches",
            Self::MavenRepo => "Maven repository",
            Self::CargoRegistry => "Cargo registry",
            Self::PubCache => "Dart pub cache",
            Self::ComposerCache => "Composer cache",
            Self::HomebrewCache => "Homebrew downloads",
            Self::CocoaPodsCache => "CocoaPods cache",
            Self::AppCache => "App caches",
            Self::WindowsTemp => "Windows Temp cache",
            Self::WindowsCrashDumps => "Windows CrashDumps",
            Self::WindowsBrowserCache => "Browser & Electron caches",
        }
    }

    /// Whether this is a shared, machine-wide cache rather than one project's output.
    pub fn is_global_cache(self) -> bool {
        JunkKind::ALL.iter().position(|k| *k == self)
            >= JunkKind::ALL.iter().position(|k| *k == JunkKind::NpmCache)
    }
}

/// Project marker files that decide whether an ambiguous folder name is build output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Markers(u16);

impl Markers {
    pub const CARGO_TOML: Markers = Markers(1);
    pub const COMPOSER_JSON: Markers = Markers(1 << 1);
    pub const PUBSPEC_YAML: Markers = Markers(1 << 2);
    pub const PODFILE: Markers = Markers(1 << 3);
    pub const PACKAGE_SWIFT: Markers = Markers(1 << 4);
    pub const MIX_EXS: Markers = Markers(1 << 5);
    pub const GRADLE: Markers = Markers(1 << 6);
    pub const CMAKE_LISTS: Markers = Markers(1 << 7);
    pub const PYVENV_CFG: Markers = Markers(1 << 8);

    /// The marker a file name represents, if any.
    pub fn from_file_name(name: &str) -> Markers {
        match name {
            "Cargo.toml" => Self::CARGO_TOML,
            "composer.json" => Self::COMPOSER_JSON,
            "pubspec.yaml" => Self::PUBSPEC_YAML,
            "Podfile" => Self::PODFILE,
            "Package.swift" => Self::PACKAGE_SWIFT,
            "mix.exs" => Self::MIX_EXS,
            "build.gradle" | "build.gradle.kts" | "settings.gradle" | "settings.gradle.kts" => {
                Self::GRADLE
            }
            "CMakeLists.txt" => Self::CMAKE_LISTS,
            "pyvenv.cfg" => Self::PYVENV_CFG,
            _ => Markers(0),
        }
    }

    pub fn contains(self, other: Markers) -> bool {
        other.0 != 0 && self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: Markers) {
        self.0 |= other.0;
    }
}

/// Classifies a directory. `siblings` are the marker files next to it (in its parent);
/// `contents` are marker files directly inside it. Ambiguous names (`target`, `vendor`,
/// `build`, `.gradle`, …) only count with the matching project marker, so e.g. Go's
/// committed `vendor/` or `~/.gradle` (which can hold credentials) are never flagged.
pub fn classify_dir(path: &Path, siblings: Markers, contents: Markers) -> Option<JunkKind> {
    let mut parts = path.iter().rev().filter_map(|p| p.to_str());
    let name = parts.next()?;
    let parent = parts.next().unwrap_or("");
    let grandparent = parts.next().unwrap_or("");
    use JunkKind::*;
    let kind = match (name, parent, grandparent) {
        ("node_modules", ..) => NodeModules,
        ("target", ..) if siblings.contains(Markers::CARGO_TOML) => RustTarget,
        ("vendor", ..) if siblings.contains(Markers::COMPOSER_JSON) => ComposerVendor,
        (".dart_tool", ..) => DartBuild,
        ("build", ..) if siblings.contains(Markers::PUBSPEC_YAML) => DartBuild,
        ("Pods", ..) if siblings.contains(Markers::PODFILE) => CocoaPods,
        (".build", ..) if siblings.contains(Markers::PACKAGE_SWIFT) => SwiftBuild,
        ("build" | ".gradle", ..) if siblings.contains(Markers::GRADLE) => GradleBuild,
        ("_build" | "deps", ..) if siblings.contains(Markers::MIX_EXS) => ElixirBuild,
        ("venv" | ".venv" | "env" | ".env", ..) if contents.contains(Markers::PYVENV_CFG) => {
            PythonVenv
        }
        ("__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" | ".tox", ..) => {
            PythonCache
        }
        (".next" | ".nuxt" | ".turbo" | ".parcel-cache" | ".svelte-kit" | ".angular", ..) => {
            JsBuildCache
        }
        ("DerivedData", ..) => XcodeDerivedData,
        ("build", ..) if siblings.contains(Markers::CMAKE_LISTS) => OtherBuild,
        (".stack-work" | "dist-newstyle" | "zig-cache" | ".zig-cache" | ".terraform", ..) => {
            OtherBuild
        }
        (n, ..) if n.starts_with("cmake-build-") => OtherBuild,
        ("_cacache", ".npm", _) | ("Cache", "npm", _) | ("npm-cache", "Local", _) => NpmCache,
        ("Yarn", "Caches", _) | ("yarn", ".cache", _) | ("Cache", "Yarn", _) => YarnCache,
        ("store", "pnpm", _) | ("store", "Cache", "pnpm") | ("pnpm", "Caches", _) => PnpmStore,
        ("pip", "Caches" | ".cache", _) | ("Cache", "pip", _) => PipCache,
        ("go-build", "Caches" | ".cache" | "Local", _) | ("mod", "pkg", "go") => GoCache,
        ("caches", ".gradle", _) => GradleCache,
        ("repository", ".m2", _) => MavenRepo,
        ("registry", ".cargo", _) => CargoRegistry,
        ("hosted", ".pub-cache", _) => PubCache,
        ("composer", "Caches" | ".cache", _) | ("cache", ".composer", _) => ComposerCache,
        ("Homebrew", "Caches", _) => HomebrewCache,
        ("CocoaPods", "Caches", _) => CocoaPodsCache,
        ("Temp", "Local", "AppData") | ("Temp", "Local", _) => WindowsTemp,
        ("CrashDumps", "Local", "AppData") | ("CrashDumps", "Local", _) => WindowsCrashDumps,
        (
            "Code Cache" | "GPUCache" | "ShaderCache" | "GrShaderCache" | "Cache_Data"
            | "CachedData",
            ..,
        ) => WindowsBrowserCache,
        _ if is_app_cache(path) => AppCache,
        _ => return None,
    };
    Some(kind)
}

/// Folders in `~/Library/Caches` that hold the caches of several apps.
const VENDORS: [&str; 3] = ["Google", "BraveSoftware", "Microsoft"];

/// Whether `path` is the cache of one app in `~/Library/Caches`. Only folders named after an app
/// ID and known browsers count: Apple manages its own, and an IDE keeps its Local History there.
fn is_app_cache(path: &Path) -> bool {
    let parts: Vec<&str> = path.iter().filter_map(|p| p.to_str()).collect();
    match parts[..] {
        ["/", "Users", _, "Library", "Caches", name] => {
            matches!(name, "Codex" | "Firefox" | "Microsoft Edge")
                || name.matches('.').count() >= 2 && !name.starts_with("com.apple.")
        }
        ["/", "Users", _, "Library", "Caches", vendor, name] => {
            VENDORS.contains(&vendor) && !name.starts_with("AndroidStudio")
        }
        _ => false,
    }
}

/// An app that is open: its name and its ID, such as `com.spotify.client`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenApp {
    pub name: String,
    pub id: String,
}

/// The open app that uses the cache at `path` in the Library of a macOS user, if any.
pub fn cache_in_use<'a>(path: &Path, open: &'a [OpenApp]) -> Option<&'a OpenApp> {
    let mut parts = path
        .iter()
        .filter_map(|p| p.to_str())
        .skip_while(|p| !matches!(*p, "Caches" | "Application Support"))
        .skip(1);
    let first = parts.next()?;
    let folder = if VENDORS.contains(&first) {
        parts.next()?
    } else {
        first
    };
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    let folder = words(folder);
    open.iter().find(|app| {
        let id = words(&app.id);
        // `com.hnc.Discord.ShipIt` belongs to `com.hnc.Discord`.
        let same_id = !id.is_empty() && folder.starts_with(&id);
        let name = words(&app.name);
        same_id || folder.iter().all(|w| name.contains(w) || id.contains(w))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(path: &str, siblings: Markers) -> Option<JunkKind> {
        classify_dir(Path::new(path), siblings, Markers::default())
    }

    #[test]
    fn classifies_unambiguous_names() {
        assert_eq!(
            kind("/p/web/node_modules", Markers::default()),
            Some(JunkKind::NodeModules)
        );
        assert_eq!(
            kind("/p/x/__pycache__", Markers::default()),
            Some(JunkKind::PythonCache)
        );
        assert_eq!(
            kind("/p/x/.dart_tool", Markers::default()),
            Some(JunkKind::DartBuild)
        );
        assert_eq!(
            kind("/p/x/cmake-build-debug", Markers::default()),
            Some(JunkKind::OtherBuild)
        );
        assert_eq!(kind("/p/x/src", Markers::default()), None);
    }

    #[test]
    fn ambiguous_names_need_their_project_marker() {
        assert_eq!(
            kind("/p/a/target", Markers::CARGO_TOML),
            Some(JunkKind::RustTarget)
        );
        assert_eq!(kind("/p/a/target", Markers::default()), None);
        assert_eq!(
            kind("/p/a/vendor", Markers::COMPOSER_JSON),
            Some(JunkKind::ComposerVendor)
        );
        // Go's vendor/ is committed source, not a cache.
        assert_eq!(kind("/p/a/vendor", Markers::default()), None);
        assert_eq!(
            kind("/p/a/build", Markers::PUBSPEC_YAML),
            Some(JunkKind::DartBuild)
        );
        assert_eq!(
            kind("/p/a/build", Markers::GRADLE),
            Some(JunkKind::GradleBuild)
        );
        assert_eq!(kind("/p/a/build", Markers::default()), None);
        assert_eq!(
            kind("/p/a/Pods", Markers::PODFILE),
            Some(JunkKind::CocoaPods)
        );
        // ~/.gradle holds gradle.properties (credentials): never junk without a project.
        assert_eq!(kind("/Users/me/.gradle", Markers::default()), None);
        let venv = classify_dir(
            Path::new("/p/a/.venv"),
            Markers::default(),
            Markers::PYVENV_CFG,
        );
        assert_eq!(venv, Some(JunkKind::PythonVenv));
        assert_eq!(kind("/p/a/.venv", Markers::default()), None);
    }

    #[test]
    fn global_caches_match_by_location() {
        let none = Markers::default();
        assert_eq!(
            kind("/Users/me/.npm/_cacache", none),
            Some(JunkKind::NpmCache)
        );
        assert_eq!(
            kind("/Users/me/Library/Caches/go-build", none),
            Some(JunkKind::GoCache)
        );
        assert_eq!(kind("/Users/me/go/pkg/mod", none), Some(JunkKind::GoCache));
        assert_eq!(
            kind("/Users/me/.gradle/caches", none),
            Some(JunkKind::GradleCache)
        );
        assert_eq!(
            kind("/Users/me/Library/Caches/composer", none),
            Some(JunkKind::ComposerCache)
        );
        assert_eq!(
            kind("/Users/me/.pub-cache/hosted", none),
            Some(JunkKind::PubCache)
        );
        assert_eq!(
            kind("/Users/me/AppData/Local/Temp", none),
            Some(JunkKind::WindowsTemp)
        );
        assert_eq!(
            kind("/Users/me/AppData/Local/CrashDumps", none),
            Some(JunkKind::WindowsCrashDumps)
        );
        assert_eq!(
            kind("/Users/me/AppData/Local/Google/Chrome/Code Cache", none),
            Some(JunkKind::WindowsBrowserCache)
        );
        assert_eq!(
            kind("/Users/me/AppData/Local/npm-cache", none),
            Some(JunkKind::NpmCache)
        );
        assert_eq!(kind("/Users/me/stuff/mod", none), None);
        assert!(JunkKind::GoCache.is_global_cache());
        assert!(!JunkKind::NodeModules.is_global_cache());
    }

    // Windows reads the root of these macOS paths as `\`.
    #[cfg(not(windows))]
    #[test]
    fn app_caches_leave_out_apple_ides_and_unknown_folders() {
        let app = |p: &str| {
            let kind = kind(&format!("/Users/me/Library/{p}"), Markers::default());
            kind == Some(JunkKind::AppCache)
        };
        assert!(app("Caches/com.spotify.client"));
        assert!(app("Caches/Google/Chrome"));
        assert!(app("Caches/Codex"));
        for p in [
            "Caches",
            "Caches/Google",
            "Caches/Google/AndroidStudio2026.1.1",
            "Caches/JetBrains",
            "Caches/JetBrains/IntelliJIdea2026.1",
            "Caches/com.apple.Music",
            "Caches/CloudKit",
            "Caches/com.spotify.client/Data",
            "Application Support/com.spotify.client",
        ] {
            assert!(!app(p), "{p}");
        }
        // Not the home folder of a user.
        let none = Markers::default();
        assert_eq!(kind("/Library/Caches/com.example.app", none), None);
        assert_eq!(
            kind(
                "/Users/me/Library/Application Support/discord/Cache/Cache_Data",
                none
            ),
            Some(JunkKind::WindowsBrowserCache)
        );
        assert!(JunkKind::AppCache.is_global_cache());
    }

    #[test]
    fn a_cache_is_in_use_while_its_app_is_open() {
        let open = [
            ("Google Chrome", "com.google.Chrome"),
            ("Discord", "com.hnc.Discord"),
            ("Antigravity IDE", "com.google.antigravity-ide"),
            ("Xcode", "com.apple.dt.Xcode"),
            ("tool", ""),
        ]
        .map(|(name, id)| OpenApp {
            name: name.into(),
            id: id.into(),
        });
        let by = |p: &str| {
            let path = Path::new("/Users/me/Library").join(p);
            cache_in_use(&path, &open).map(|a| a.name.as_str())
        };
        assert_eq!(by("Caches/Google/Chrome"), Some("Google Chrome"));
        assert_eq!(by("Caches/com.hnc.Discord.ShipIt"), Some("Discord"));
        assert_eq!(
            by("Application Support/discord/Cache/Cache_Data"),
            Some("Discord")
        );
        assert_eq!(
            by("Application Support/Antigravity IDE/CachedData"),
            Some("Antigravity IDE")
        );
        assert_eq!(by("Application Support/Code/CachedData"), None);
        assert_eq!(by("Caches/com.spotify.client"), None);
        assert_eq!(by("Caches/BraveSoftware/Brave-Browser"), None);
    }

    #[test]
    fn markers_from_file_names() {
        let mut m = Markers::default();
        m.insert(Markers::from_file_name("Cargo.toml"));
        m.insert(Markers::from_file_name("README.md"));
        assert!(m.contains(Markers::CARGO_TOML));
        assert!(!m.contains(Markers::GRADLE));
    }
}
