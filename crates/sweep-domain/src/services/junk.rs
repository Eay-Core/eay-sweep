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
    WindowsTemp,
    WindowsCrashDumps,
    WindowsBrowserCache,
}

impl JunkKind {
    /// Every kind, in display order.
    pub const ALL: [JunkKind; 28] = [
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
            Self::WindowsTemp => "Windows Temp cache",
            Self::WindowsCrashDumps => "Windows CrashDumps",
            Self::WindowsBrowserCache => "App / browser GPU & code cache",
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
        ("store", "pnpm", _) | ("store", "Cache", "pnpm") => PnpmStore,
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
        ("Code Cache" | "GPUCache" | "ShaderCache" | "GrShaderCache", ..) => WindowsBrowserCache,
        _ => return None,
    };
    Some(kind)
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

    #[test]
    fn markers_from_file_names() {
        let mut m = Markers::default();
        m.insert(Markers::from_file_name("Cargo.toml"));
        m.insert(Markers::from_file_name("README.md"));
        assert!(m.contains(Markers::CARGO_TOML));
        assert!(!m.contains(Markers::GRADLE));
    }
}
