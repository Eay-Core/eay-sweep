use serde::{Deserialize, Serialize};

/// Category of a regenerable cache / build-artifact directory that is safe to clean.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JunkKind {
    NodeModules,
    RustTarget,
    PythonCache,
    GradleCache,
    XcodeDerivedData,
    JsBuildCache,
}

impl JunkKind {
    /// Every kind, in display order.
    pub const ALL: [JunkKind; 6] = [
        JunkKind::NodeModules,
        JunkKind::RustTarget,
        JunkKind::PythonCache,
        JunkKind::GradleCache,
        JunkKind::XcodeDerivedData,
        JunkKind::JsBuildCache,
    ];

    /// Short human-readable label for UI and plan reasons.
    pub fn label(self) -> &'static str {
        match self {
            Self::NodeModules => "node_modules",
            Self::RustTarget => "Rust target/",
            Self::PythonCache => "Python cache",
            Self::GradleCache => "Gradle cache",
            Self::XcodeDerivedData => "Xcode DerivedData",
            Self::JsBuildCache => "JS build cache",
        }
    }
}

/// Classifies a directory by its name. `target` only counts as junk next to a `Cargo.toml`,
/// so unrelated folders that happen to be called `target` are never flagged.
pub fn classify_dir(name: &str, has_cargo_toml_sibling: bool) -> Option<JunkKind> {
    match name {
        "node_modules" => Some(JunkKind::NodeModules),
        "target" if has_cargo_toml_sibling => Some(JunkKind::RustTarget),
        "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => {
            Some(JunkKind::PythonCache)
        }
        ".gradle" => Some(JunkKind::GradleCache),
        "DerivedData" => Some(JunkKind::XcodeDerivedData),
        ".next" | ".nuxt" | ".turbo" | ".parcel-cache" | ".svelte-kit" => {
            Some(JunkKind::JsBuildCache)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_known_junk_dirs() {
        assert_eq!(
            classify_dir("node_modules", false),
            Some(JunkKind::NodeModules)
        );
        assert_eq!(
            classify_dir("__pycache__", false),
            Some(JunkKind::PythonCache)
        );
        assert_eq!(classify_dir(".next", false), Some(JunkKind::JsBuildCache));
        assert_eq!(classify_dir("src", false), None);
    }

    #[test]
    fn target_needs_cargo_toml_sibling() {
        assert_eq!(classify_dir("target", true), Some(JunkKind::RustTarget));
        assert_eq!(classify_dir("target", false), None);
    }
}
