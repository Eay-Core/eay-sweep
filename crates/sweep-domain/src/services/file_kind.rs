use serde::{Deserialize, Serialize};

/// Broad file type, decided by extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileCategory {
    Images,
    Video,
    Audio,
    Documents,
    Archives,
    DiskImages,
    Code,
    Other,
}

impl FileCategory {
    pub const ALL: [FileCategory; 8] = [
        FileCategory::Images,
        FileCategory::Video,
        FileCategory::Audio,
        FileCategory::Documents,
        FileCategory::Archives,
        FileCategory::DiskImages,
        FileCategory::Code,
        FileCategory::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Images => "Images",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Documents => "Documents",
            Self::Archives => "Archives",
            Self::DiskImages => "Disk images & installers",
            Self::Code => "Source code",
            Self::Other => "Other",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Programming language of a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    Rust,
    Go,
    TypeScript,
    JavaScript,
    Python,
    Php,
    Dart,
    Java,
    Kotlin,
    Swift,
    C,
    Cpp,
    CSharp,
    Ruby,
    Elixir,
    Shell,
    Web,
}

impl Language {
    pub const ALL: [Language; 17] = [
        Language::Rust,
        Language::Go,
        Language::TypeScript,
        Language::JavaScript,
        Language::Python,
        Language::Php,
        Language::Dart,
        Language::Java,
        Language::Kotlin,
        Language::Swift,
        Language::C,
        Language::Cpp,
        Language::CSharp,
        Language::Ruby,
        Language::Elixir,
        Language::Shell,
        Language::Web,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
            Self::Go => "Go",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Python => "Python",
            Self::Php => "PHP",
            Self::Dart => "Dart",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::Swift => "Swift",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::CSharp => "C#",
            Self::Ruby => "Ruby",
            Self::Elixir => "Elixir",
            Self::Shell => "Shell",
            Self::Web => "HTML / CSS",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

/// Category (and language, for source files) of a file name.
pub fn categorize(file_name: &str) -> (FileCategory, Option<Language>) {
    use FileCategory::*;
    use Language::*;
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return (Other, None);
    };
    let ext = ext.to_ascii_lowercase();
    let lang = match ext.as_str() {
        "rs" => Rust,
        "go" => Go,
        "ts" | "tsx" | "mts" | "cts" => TypeScript,
        "js" | "jsx" | "mjs" | "cjs" | "vue" | "svelte" => JavaScript,
        "py" | "pyi" => Python,
        "php" => Php,
        "dart" => Dart,
        "java" => Java,
        "kt" | "kts" => Kotlin,
        "swift" => Swift,
        "c" | "h" => C,
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "mm" => Cpp,
        "cs" => CSharp,
        "rb" => Ruby,
        "ex" | "exs" => Elixir,
        "sh" | "bash" | "zsh" | "fish" => Shell,
        "html" | "htm" | "css" | "scss" | "sass" | "less" => Web,
        _ => {
            let category = match ext.as_str() {
                "jpg" | "jpeg" | "png" | "gif" | "heic" | "webp" | "tiff" | "bmp" | "cr2"
                | "nef" | "arw" | "dng" | "svg" | "psd" | "ico" => Images,
                "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" | "flv" => Video,
                "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "aiff" | "opus" => Audio,
                "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pages" | "numbers"
                | "key" | "txt" | "md" | "rtf" | "csv" | "epub" | "odt" => Documents,
                "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => Archives,
                "dmg" | "iso" | "pkg" | "img" | "vmdk" | "qcow2" | "vdi" | "raw" | "ipa"
                | "apk" | "exe" | "msi" => DiskImages,
                _ => Other,
            };
            return (category, None);
        }
    };
    (Code, Some(lang))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categorizes_by_extension() {
        assert_eq!(
            categorize("main.rs"),
            (FileCategory::Code, Some(Language::Rust))
        );
        assert_eq!(
            categorize("App.TSX"),
            (FileCategory::Code, Some(Language::TypeScript))
        );
        assert_eq!(categorize("IMG_0001.HEIC"), (FileCategory::Images, None));
        assert_eq!(categorize("movie.mov"), (FileCategory::Video, None));
        assert_eq!(categorize("Docker.raw"), (FileCategory::DiskImages, None));
        assert_eq!(categorize("Makefile"), (FileCategory::Other, None));
        assert_eq!(
            categorize("installer.dmg"),
            (FileCategory::DiskImages, None)
        );
    }
}
