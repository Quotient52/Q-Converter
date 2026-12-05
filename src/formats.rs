//! Central format registry.
//!
//! Every conversion category and every supported extension lives here so the
//! UI, the conversion engine and the updater all agree on one source of truth.
//! Keeping this data in one place makes it trivial to add new formats.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Category {
    Image,
    Document,
    Data,
    Media,
    Archive,
}

impl Category {
    pub const ALL: [Category; 5] = [
        Category::Image,
        Category::Document,
        Category::Data,
        Category::Media,
        Category::Archive,
    ];

    /// Human readable name shown in the sidebar.
    pub fn label(self) -> &'static str {
        match self {
            Category::Image => "Görseller",
            Category::Document => "Belgeler",
            Category::Data => "Veri & Tablo",
            Category::Media => "Ses & Video",
            Category::Archive => "Arşivler",
        }
    }

    /// Three letter tag rendered inside the category tile.
    pub fn tag(self) -> &'static str {
        match self {
            Category::Image => "IMG",
            Category::Document => "DOC",
            Category::Data => "DAT",
            Category::Media => "A/V",
            Category::Archive => "ZIP",
        }
    }

    /// Short description used in tooltips / empty state.
    pub fn hint(self) -> &'static str {
        match self {
            Category::Image => "PNG, JPG, WEBP, ICO, TIFF, BMP, GIF, SVG",
            Category::Document => "PDF, Word, TXT, Markdown, HTML",
            Category::Data => "JSON, YAML, XML, CSV, Excel",
            Category::Media => "MP3, WAV, FLAC, MP4, MKV, AVI, GIF",
            Category::Archive => "ZIP, TAR, TAR.GZ arşivleri",
        }
    }

    pub fn targets(self) -> &'static [&'static str] {
        match self {
            Category::Image => IMAGE_TARGETS,
            Category::Document => DOCUMENT_TARGETS,
            Category::Data => DATA_TARGETS,
            Category::Media => MEDIA_TARGETS,
            Category::Archive => ARCHIVE_TARGETS,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Category::Image => "image",
            Category::Document => "document",
            Category::Data => "data",
            Category::Media => "media",
            Category::Archive => "archive",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Category::ALL.into_iter().find(|c| c.key() == key)
    }
}

// ---------------------------------------------------------------------------
// Supported input extensions
// ---------------------------------------------------------------------------

pub const IMAGE_SOURCE: &[&str] = &[
    "png", "jpg", "jpeg", "jpe", "jfif", "webp", "bmp", "gif", "tif", "tiff", "ico", "svg", "tga",
    "pnm", "ppm", "pgm", "pbm", "qoi", "dds",
];

pub const DOCUMENT_SOURCE: &[&str] = &[
    "pdf", "txt", "text", "md", "markdown", "html", "htm", "xhtml", "docx", "rtf",
];

pub const DATA_SOURCE: &[&str] = &[
    "json", "yaml", "yml", "xml", "csv", "tsv", "xlsx", "xlsm", "xls", "xlsb", "ods",
];

pub const MEDIA_SOURCE: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "oga", "opus", "wma", "mp4", "m4v", "mkv", "avi",
    "mov", "webm", "wmv", "flv", "mpeg", "mpg", "ts", "gif",
];

pub const ARCHIVE_SOURCE: &[&str] = &["zip", "jar", "tar", "tar.gz", "tgz", "gz"];

// ---------------------------------------------------------------------------
// Supported output extensions
// ---------------------------------------------------------------------------

pub const IMAGE_TARGETS: &[&str] = &[
    "png", "jpg", "webp", "bmp", "gif", "tiff", "ico", "tga", "pnm", "qoi", "svg", "pdf",
];

pub const DOCUMENT_TARGETS: &[&str] = &["pdf", "txt", "md", "html", "docx"];

pub const DATA_TARGETS: &[&str] = &["json", "yaml", "xml", "csv", "tsv", "xlsx"];

pub const MEDIA_TARGETS: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "mp4", "mkv", "webm", "avi", "mov", "gif",
    "png", "jpg",
];

pub const ARCHIVE_TARGETS: &[&str] = &["zip", "tar", "tar.gz"];

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Lowercase extension of a path. Handles compound endings such as `.tar.gz`.
pub fn extension(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.ends_with(".tar.gz") {
        return "tar.gz".to_string();
    }
    if name.ends_with(".tar.bz2") {
        return "tar.bz2".to_string();
    }
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn category_of(ext: &str) -> Option<Category> {
    if IMAGE_SOURCE.contains(&ext) {
        Some(Category::Image)
    } else if ARCHIVE_SOURCE.contains(&ext) {
        Some(Category::Archive)
    } else if MEDIA_SOURCE.contains(&ext) && ext != "gif" {
        Some(Category::Media)
    } else if DOCUMENT_SOURCE.contains(&ext) {
        Some(Category::Document)
    } else if DATA_SOURCE.contains(&ext) {
        Some(Category::Data)
    } else {
        None
    }
}

/// Pretty name of a format, e.g. `png` -> `PNG`.
pub fn label(ext: &str) -> String {
    match ext {
        "jpeg" | "jpe" | "jfif" => "JPG".to_string(),
        "tif" => "TIFF".to_string(),
        "yml" => "YAML".to_string(),
        "htm" | "xhtml" => "HTML".to_string(),
        "markdown" => "MD".to_string(),
        "text" => "TXT".to_string(),
        "m4v" => "MP4".to_string(),
        "mpeg" => "MPG".to_string(),
        other => other.to_uppercase(),
    }
}

/// Which engine should handle `src -> dst`? `None` means the combination is not
/// supported and the UI reports a friendly error instead of trying.
pub fn handler_for(src: &str, dst: &str) -> Option<Category> {
    let src_image = IMAGE_SOURCE.contains(&src);
    let src_media = MEDIA_SOURCE.contains(&src);

    if src == "svg" || dst == "svg" {
        return Some(Category::Image);
    }
    if src_image && IMAGE_TARGETS.contains(&dst) {
        return Some(Category::Image);
    }
    if src_media && MEDIA_TARGETS.contains(&dst) {
        return Some(Category::Media);
    }
    if DOCUMENT_SOURCE.contains(&src) && DOCUMENT_TARGETS.contains(&dst) {
        return Some(Category::Document);
    }
    if DATA_SOURCE.contains(&src) && DATA_TARGETS.contains(&dst) {
        return Some(Category::Data);
    }
    if ARCHIVE_SOURCE.contains(&src) && ARCHIVE_TARGETS.contains(&dst) {
        return Some(Category::Archive);
    }
    None
}

/// Formats offered for a given source extension.
pub fn targets_for(ext: &str) -> Vec<&'static str> {
    if ext == "gif" {
        // Animated GIFs may go either way: still image formats *or* video.
        let mut merged = IMAGE_TARGETS.to_vec();
        for target in MEDIA_TARGETS {
            if !merged.contains(target) {
                merged.push(target);
            }
        }
        return merged;
    }
    match category_of(ext) {
        Some(category) => category.targets().to_vec(),
        None => Category::Image.targets().to_vec(),
    }
}

/// All extensions accepted by the file picker.
pub fn all_input_extensions() -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for list in [
        IMAGE_SOURCE,
        DOCUMENT_SOURCE,
        DATA_SOURCE,
        MEDIA_SOURCE,
        ARCHIVE_SOURCE,
    ] {
        for extension in list {
            if !all.iter().any(|existing| existing == extension) {
                all.push((*extension).to_string());
            }
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn compound_extension_is_detected() {
        assert_eq!(extension(Path::new("backup.tar.gz")), "tar.gz");
        assert_eq!(extension(Path::new("photo.JPG")), "jpg");
    }

    #[test]
    fn handler_resolution_works() {
        assert_eq!(handler_for("png", "webp"), Some(Category::Image));
        assert_eq!(handler_for("svg", "png"), Some(Category::Image));
        assert_eq!(handler_for("png", "pdf"), Some(Category::Image));
        assert_eq!(handler_for("mp4", "mp3"), Some(Category::Media));
        assert_eq!(handler_for("gif", "mp4"), Some(Category::Media));
        assert_eq!(handler_for("pdf", "docx"), Some(Category::Document));
        assert_eq!(handler_for("csv", "xlsx"), Some(Category::Data));
        assert_eq!(handler_for("tar.gz", "zip"), Some(Category::Archive));
        assert_eq!(handler_for("png", "mp3"), None);
    }

    #[test]
    fn targets_cover_expected_formats() {
        let targets = targets_for("png");
        assert!(targets.contains(&"png"));
        assert!(targets.contains(&"webp"));
        assert!(targets.contains(&"pdf"));

        let gif_targets = targets_for("gif");
        assert!(gif_targets.contains(&"mp4"));
        assert!(gif_targets.contains(&"png"));
    }

    #[test]
    fn extension_list_is_complete_and_unique() {
        let all = all_input_extensions();
        assert!(all.contains(&"pdf".to_string()));
        assert!(all.contains(&"mp4".to_string()));
        let mut sorted = all.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len());
    }
}
