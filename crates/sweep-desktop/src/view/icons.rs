//! Brand and language icon resolver using `eayui-icons` built-in tech glyphs.

use eayui_components::IconKind;
use eayui_core::Rgba;
use std::path::Path;
use sweep_domain::entities::dev_deep::{DeepCategory, DeepCleanItem};
use sweep_domain::entities::repo::GitRepoEntry;
use sweep_domain::services::file_kind::{FileCategory, Language, categorize};
use sweep_domain::services::junk::JunkKind;

/// Resolves a file path to its best matching brand/language icon and authentic tint color.
pub fn file_icon(path: &Path) -> (IconKind, Option<Rgba>) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return (IconKind::File, None);
    };
    let lower = name.to_ascii_lowercase();

    // Special filenames first.
    if lower == "dockerfile"
        || lower.starts_with("dockerfile.")
        || lower.starts_with("docker-compose")
        || lower.starts_with("compose.y")
    {
        return (IconKind::Docker, Some(Rgba::hex(0x2496ED)));
    }
    if matches!(lower.as_str(), "cargo.toml" | "cargo.lock") {
        return (IconKind::Rust, Some(Rgba::hex(0xF74C00)));
    }
    if lower == "tsconfig.json" || (lower.starts_with("tsconfig.") && lower.ends_with(".json")) {
        return (IconKind::TypeScript, Some(Rgba::hex(0x3178C6)));
    }
    if matches!(lower.as_str(), "package.json" | "package-lock.json") {
        return (IconKind::JavaScript, Some(Rgba::hex(0xF7DF1E)));
    }
    if lower.starts_with("next.config.") {
        return (IconKind::NextJs, Some(Rgba::hex(0xD4D4D8)));
    }
    if lower.starts_with("tailwind.config.") {
        return (IconKind::Tailwind, Some(Rgba::hex(0x38BDF8)));
    }
    if matches!(
        lower.as_str(),
        ".gitignore" | ".gitmodules" | ".gitattributes"
    ) {
        return (IconKind::GitBranch, Some(Rgba::hex(0xF05032)));
    }

    // Extension matching.
    if let Some((_, ext)) = lower.rsplit_once('.') {
        match ext {
            "rs" => return (IconKind::Rust, Some(Rgba::hex(0xF74C00))),
            "ts" | "mts" | "cts" => return (IconKind::TypeScript, Some(Rgba::hex(0x3178C6))),
            "js" | "mjs" | "cjs" => return (IconKind::JavaScript, Some(Rgba::hex(0xF7DF1E))),
            "tsx" | "jsx" => return (IconKind::ReactBrand, Some(Rgba::hex(0x61DAFB))),
            "vue" => return (IconKind::VueBrand, Some(Rgba::hex(0x42B883))),
            "py" | "pyi" | "ipynb" => return (IconKind::Python, Some(Rgba::hex(0x3776AB))),
            "go" => return (IconKind::GoLang, Some(Rgba::hex(0x00ADD8))),
            "c" | "h" => return (IconKind::CLang, Some(Rgba::hex(0x659AD2))),
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "mm" => {
                return (IconKind::Cpp, Some(Rgba::hex(0x3B82F6)));
            }
            "cs" => return (IconKind::CSharp, Some(Rgba::hex(0x9B4F96))),
            "java" | "jar" => return (IconKind::Java, Some(Rgba::hex(0xED8B00))),
            "kt" | "kts" => return (IconKind::Kotlin, Some(Rgba::hex(0x7F52FF))),
            "swift" => return (IconKind::Swift, Some(Rgba::hex(0xF05138))),
            "dart" => return (IconKind::Dart, Some(Rgba::hex(0x0175C2))),
            "php" => return (IconKind::Php, Some(Rgba::hex(0x777BB4))),
            "rb" => return (IconKind::Ruby, Some(Rgba::hex(0xCC342D))),
            "zig" => return (IconKind::Zig, Some(Rgba::hex(0xF7A41D))),
            "ex" | "exs" => return (IconKind::Elixir, Some(Rgba::hex(0x9D6CD2))),
            "scala" => return (IconKind::Scala, Some(Rgba::hex(0xDC322F))),
            "hs" => return (IconKind::Haskell, Some(Rgba::hex(0x8B78C4))),
            "lua" => return (IconKind::Lua, Some(Rgba::hex(0x3B82F6))),
            "r" => return (IconKind::Rlang, Some(Rgba::hex(0x276DC3))),
            "jl" => return (IconKind::Julia, Some(Rgba::hex(0x9558B2))),
            "pl" | "pm" => return (IconKind::Perl, Some(Rgba::hex(0x60A5FA))),
            "html" | "htm" => return (IconKind::Html5, Some(Rgba::hex(0xE34F26))),
            "css" | "scss" | "sass" | "less" => return (IconKind::Css3, Some(Rgba::hex(0x38BDF8))),
            "sql" | "sqlite" | "sqlite3" | "db" => {
                return (IconKind::Sql, Some(Rgba::hex(0x38BDF8)));
            }
            "graphql" | "gql" => return (IconKind::GraphQl, Some(Rgba::hex(0xE10098))),
            "wasm" | "wat" => return (IconKind::WebAssembly, Some(Rgba::hex(0x654FF0))),
            "sh" | "bash" | "zsh" | "fish" => return (IconKind::Bash, Some(Rgba::hex(0x4EAA25))),
            "sol" => return (IconKind::Solidity, Some(Rgba::hex(0x9CA3AF))),
            "md" | "mdx" => return (IconKind::Markdown, Some(Rgba::hex(0x94A3B8))),
            "json" | "jsonc" | "json5" => return (IconKind::FileJson, Some(Rgba::hex(0xF59E0B))),
            "csv" | "xls" | "xlsx" | "numbers" => {
                return (IconKind::FileSpreadsheet, Some(Rgba::hex(0x22C55E)));
            }
            "fig" => return (IconKind::Figma, Some(Rgba::hex(0xF24E1E))),
            "dmg" | "pkg" | "ipa" => return (IconKind::Apple, Some(Rgba::hex(0xA3A3A3))),
            "exe" | "msi" => return (IconKind::Microsoft, Some(Rgba::hex(0x00A4EF))),
            _ => {}
        }
    }

    // Category fallback.
    let (cat, _) = categorize(name);
    match cat {
        FileCategory::Images => (IconKind::FileImage, Some(Rgba::hex(0xA78BFA))),
        FileCategory::Video => (IconKind::FileVideo, Some(Rgba::hex(0xF472B6))),
        FileCategory::Audio => (IconKind::FileAudio, Some(Rgba::hex(0x34D399))),
        FileCategory::Archives => (IconKind::FileArchive, Some(Rgba::hex(0xFBBF24))),
        FileCategory::DiskImages => (IconKind::HardDrive, Some(Rgba::hex(0x94A3B8))),
        FileCategory::Documents => (IconKind::File, Some(Rgba::hex(0x60A5FA))),
        FileCategory::Code => (IconKind::Code, None),
        FileCategory::Other => (IconKind::File, None),
    }
}

/// Brand icon and tint color for each detected programming language.
pub fn language_icon(lang: Language) -> (IconKind, Rgba) {
    match lang {
        Language::Rust => (IconKind::Rust, Rgba::hex(0xF74C00)),
        Language::Go => (IconKind::GoLang, Rgba::hex(0x00ADD8)),
        Language::TypeScript => (IconKind::TypeScript, Rgba::hex(0x3178C6)),
        Language::JavaScript => (IconKind::JavaScript, Rgba::hex(0xF7DF1E)),
        Language::Python => (IconKind::Python, Rgba::hex(0x3776AB)),
        Language::Php => (IconKind::Php, Rgba::hex(0x777BB4)),
        Language::Dart => (IconKind::Dart, Rgba::hex(0x0175C2)),
        Language::Java => (IconKind::Java, Rgba::hex(0xED8B00)),
        Language::Kotlin => (IconKind::Kotlin, Rgba::hex(0x7F52FF)),
        Language::Swift => (IconKind::Swift, Rgba::hex(0xF05138)),
        Language::C => (IconKind::CLang, Rgba::hex(0x659AD2)),
        Language::Cpp => (IconKind::Cpp, Rgba::hex(0x3B82F6)),
        Language::CSharp => (IconKind::CSharp, Rgba::hex(0x9B4F96)),
        Language::Ruby => (IconKind::Ruby, Rgba::hex(0xCC342D)),
        Language::Elixir => (IconKind::Elixir, Rgba::hex(0x9D6CD2)),
        Language::Shell => (IconKind::Bash, Rgba::hex(0x4EAA25)),
        Language::Web => (IconKind::Html5, Rgba::hex(0xE34F26)),
    }
}

/// Brand icon and tint color for each regenerable junk category.
pub fn junk_icon(kind: JunkKind) -> (IconKind, Rgba) {
    match kind {
        JunkKind::RustTarget | JunkKind::CargoRegistry => (IconKind::Rust, Rgba::hex(0xF74C00)),
        JunkKind::NodeModules | JunkKind::NpmCache | JunkKind::YarnCache | JunkKind::PnpmStore => {
            (IconKind::JavaScript, Rgba::hex(0xF7DF1E))
        }
        JunkKind::JsBuildCache => (IconKind::NextJs, Rgba::hex(0xD4D4D8)),
        JunkKind::ComposerVendor | JunkKind::ComposerCache => (IconKind::Php, Rgba::hex(0x777BB4)),
        JunkKind::DartBuild | JunkKind::PubCache => (IconKind::Dart, Rgba::hex(0x0175C2)),
        JunkKind::CocoaPods
        | JunkKind::SwiftBuild
        | JunkKind::CocoaPodsCache
        | JunkKind::XcodeDerivedData => (IconKind::Swift, Rgba::hex(0xF05138)),
        JunkKind::GradleBuild | JunkKind::GradleCache | JunkKind::MavenRepo => {
            (IconKind::Java, Rgba::hex(0xED8B00))
        }
        JunkKind::ElixirBuild => (IconKind::Elixir, Rgba::hex(0x9D6CD2)),
        JunkKind::PythonVenv | JunkKind::PythonCache | JunkKind::PipCache => {
            (IconKind::Python, Rgba::hex(0x3776AB))
        }
        JunkKind::GoCache => (IconKind::GoLang, Rgba::hex(0x00ADD8)),
        JunkKind::HomebrewCache | JunkKind::AppCache => (IconKind::Apple, Rgba::hex(0xA3A3A3)),
        JunkKind::WindowsBrowserCache => (IconKind::Globe, Rgba::hex(0x94A3B8)),
        JunkKind::WindowsTemp | JunkKind::WindowsCrashDumps => {
            (IconKind::Microsoft, Rgba::hex(0x00A4EF))
        }
        JunkKind::OtherBuild => (IconKind::FolderCode, Rgba::hex(0x94A3B8)),
    }
}

/// Brand icon inferred from a Git repository's build artifact folders.
pub fn repo_icon(repo: &GitRepoEntry) -> (IconKind, Option<Rgba>) {
    for a in &repo.artifacts {
        let lower = a.label.to_ascii_lowercase();
        if lower.contains("target") {
            return (IconKind::Rust, Some(Rgba::hex(0xF74C00)));
        }
        if lower.contains(".next") || lower.contains(".nuxt") {
            return (IconKind::NextJs, Some(Rgba::hex(0xD4D4D8)));
        }
        if lower.contains("node_modules") {
            return (IconKind::JavaScript, Some(Rgba::hex(0xF7DF1E)));
        }
        if lower.contains("venv") || lower.contains("__pycache__") {
            return (IconKind::Python, Some(Rgba::hex(0x3776AB)));
        }
        if lower.contains("vendor") {
            return (IconKind::Php, Some(Rgba::hex(0x777BB4)));
        }
        if lower.contains("pods") || lower.contains(".build") {
            return (IconKind::Swift, Some(Rgba::hex(0xF05138)));
        }
        if lower.contains(".gradle") {
            return (IconKind::Java, Some(Rgba::hex(0xED8B00)));
        }
        if lower.contains(".dart_tool") {
            return (IconKind::Dart, Some(Rgba::hex(0x0175C2)));
        }
    }
    (IconKind::GitBranch, Some(Rgba::hex(0xF05032)))
}

/// Brand icon inferred from an installed application's name or bundle identifier.
pub fn app_icon(name: &str, bundle_id: Option<&str>) -> (IconKind, Option<Rgba>) {
    let haystack = format!("{} {}", name, bundle_id.unwrap_or("")).to_ascii_lowercase();
    if haystack.contains("vscode") || haystack.contains("visual studio code") {
        (IconKind::VsCode, Some(Rgba::hex(0x007ACC)))
    } else if haystack.contains("cursor") {
        (IconKind::VsCode, Some(Rgba::hex(0x94A3B8)))
    } else if haystack.contains("docker") {
        (IconKind::Docker, Some(Rgba::hex(0x2496ED)))
    } else if haystack.contains("figma") {
        (IconKind::Figma, Some(Rgba::hex(0xF24E1E)))
    } else if haystack.contains("notion") {
        (IconKind::Notion, Some(Rgba::hex(0xE4E4E7)))
    } else if haystack.contains("discord") {
        (IconKind::Discord, Some(Rgba::hex(0x5865F2)))
    } else if haystack.contains("slack") {
        (IconKind::Slack, Some(Rgba::hex(0xE01E5A)))
    } else if haystack.contains("spotify") {
        (IconKind::Spotify, Some(Rgba::hex(0x1DB954)))
    } else if haystack.contains("telegram") {
        (IconKind::Telegram, Some(Rgba::hex(0x26A5E4)))
    } else if haystack.contains("whatsapp") {
        (IconKind::WhatsApp, Some(Rgba::hex(0x25D366)))
    } else if haystack.contains("linear") {
        (IconKind::Linear, Some(Rgba::hex(0x5E6AD2)))
    } else if haystack.contains("chrome") || haystack.contains("google") {
        (IconKind::Google, Some(Rgba::hex(0x4285F4)))
    } else if haystack.contains("xcode")
        || haystack.contains("safari")
        || haystack.contains("apple")
    {
        (IconKind::Apple, Some(Rgba::hex(0xA3A3A3)))
    } else if haystack.contains("microsoft")
        || haystack.contains("edge")
        || haystack.contains("teams")
    {
        (IconKind::Microsoft, Some(Rgba::hex(0x00A4EF)))
    } else if haystack.contains("claude") || haystack.contains("anthropic") {
        (IconKind::Claude, Some(Rgba::hex(0xD97757)))
    } else if haystack.contains("chatgpt") || haystack.contains("openai") {
        (IconKind::OpenAi, Some(Rgba::hex(0x10A37F)))
    } else if haystack.contains("github") {
        (IconKind::GitHub, Some(Rgba::hex(0xE4E4E7)))
    } else {
        (IconKind::Package, None)
    }
}

/// Brand icon for deep developer & AI model cache entries.
pub fn deep_icon(item: &DeepCleanItem) -> (IconKind, Option<Rgba>) {
    let label = item.label.to_ascii_lowercase();
    if label.contains("huggingface") || label.contains("hugging face") {
        (IconKind::HuggingFace, Some(Rgba::hex(0xFFD21E)))
    } else if label.contains("xcode") || label.contains("simulator") || label.contains("homebrew") {
        (IconKind::Apple, Some(Rgba::hex(0xA3A3A3)))
    } else if label.contains("cargo") || label.contains("rust") {
        (IconKind::Rust, Some(Rgba::hex(0xF74C00)))
    } else if label.contains("uv")
        || label.contains("pip")
        || label.contains("torch")
        || label.contains("whisper")
        || label.contains("python")
    {
        (IconKind::Python, Some(Rgba::hex(0x3776AB)))
    } else if label.contains("npm") || label.contains("yarn") || label.contains("pnpm") {
        (IconKind::JavaScript, Some(Rgba::hex(0xF7DF1E)))
    } else if label.contains("docker") {
        (IconKind::Docker, Some(Rgba::hex(0x2496ED)))
    } else {
        match item.category {
            DeepCategory::AiModels => (IconKind::Brain, Some(Rgba::hex(0xE0A458))),
            DeepCategory::XcodeSimulators => (IconKind::Apple, Some(Rgba::hex(0xA3A3A3))),
            DeepCategory::Docker => (IconKind::Docker, Some(Rgba::hex(0x2496ED))),
            DeepCategory::PackageCaches => (IconKind::Package, Some(Rgba::hex(0x5EC48E))),
        }
    }
}

/// Brand icon inferred from a running OS process name or command line.
pub fn process_icon(name: &str, command: &str) -> (IconKind, Option<Rgba>) {
    let haystack = format!("{name} {command}").to_ascii_lowercase();
    if haystack.contains("rustc")
        || haystack.contains("cargo")
        || haystack.contains("rust-analyzer")
    {
        (IconKind::Rust, Some(Rgba::hex(0xF74C00)))
    } else if haystack.contains("node") || haystack.contains("bun") || haystack.contains("deno") {
        (IconKind::JavaScript, Some(Rgba::hex(0xF7DF1E)))
    } else if haystack.contains("python") || haystack.contains("uvicorn") {
        (IconKind::Python, Some(Rgba::hex(0x3776AB)))
    } else if haystack.contains("gopls") {
        (IconKind::GoLang, Some(Rgba::hex(0x00ADD8)))
    } else if haystack.contains("docker") || haystack.contains("colima") {
        (IconKind::Docker, Some(Rgba::hex(0x2496ED)))
    } else if haystack.contains("java") || haystack.contains("gradle") {
        (IconKind::Java, Some(Rgba::hex(0xED8B00)))
    } else if haystack.contains("code") || haystack.contains("cursor") {
        (IconKind::VsCode, Some(Rgba::hex(0x007ACC)))
    } else if haystack.contains("chrome") {
        (IconKind::Google, Some(Rgba::hex(0x4285F4)))
    } else if haystack.contains("slack") {
        (IconKind::Slack, Some(Rgba::hex(0xE01E5A)))
    } else if haystack.contains("discord") {
        (IconKind::Discord, Some(Rgba::hex(0x5865F2)))
    } else if haystack.contains("spotify") {
        (IconKind::Spotify, Some(Rgba::hex(0x1DB954)))
    } else if haystack.contains("figma") {
        (IconKind::Figma, Some(Rgba::hex(0xF24E1E)))
    } else if haystack.contains("notion") {
        (IconKind::Notion, Some(Rgba::hex(0xE4E4E7)))
    } else if haystack.contains("claude") {
        (IconKind::Claude, Some(Rgba::hex(0xD97757)))
    } else {
        (IconKind::Activity, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_common_file_brand_icons() {
        assert_eq!(file_icon(Path::new("index.js")).0, IconKind::JavaScript);
        assert_eq!(file_icon(Path::new("app.ts")).0, IconKind::TypeScript);
        assert_eq!(file_icon(Path::new("Button.tsx")).0, IconKind::ReactBrand);
        assert_eq!(file_icon(Path::new("main.rs")).0, IconKind::Rust);
        assert_eq!(file_icon(Path::new("train.py")).0, IconKind::Python);
        assert_eq!(file_icon(Path::new("server.go")).0, IconKind::GoLang);
        assert_eq!(file_icon(Path::new("Dockerfile")).0, IconKind::Docker);
        assert_eq!(file_icon(Path::new("Cargo.toml")).0, IconKind::Rust);
        assert_eq!(file_icon(Path::new("Installer.dmg")).0, IconKind::Apple);
    }

    #[test]
    fn resolves_all_language_icons() {
        for lang in Language::ALL {
            let (icon, _color) = language_icon(lang);
            assert_ne!(icon, IconKind::File);
        }
    }
}
