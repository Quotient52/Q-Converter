//! System font discovery.
//!
//! The app deliberately ships without font binaries: it reuses the modern
//! system UI font (Segoe UI on Windows, DejaVu Sans on Linux, Arial on macOS).
//! The same bytes are embedded into generated PDFs, which is what finally
//! enables real Turkish characters (`ş`, `ğ`, `ı`, `İ`, `₺`) instead of the
//! old transliteration fallback.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::sync::OnceLock;

pub struct FontSet {
    pub regular: Vec<u8>,
    pub bold: Option<Vec<u8>>,
    pub name: String,
}

static CACHE: OnceLock<Option<FontSet>> = OnceLock::new();

#[cfg(target_os = "windows")]
const REGULAR: &[&str] = &["C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"];
#[cfg(target_os = "windows")]
const BOLD: &[&str] = &[
    "C:/Windows/Fonts/seguisb.ttf",
    "C:/Windows/Fonts/arialbd.ttf",
];

#[cfg(target_os = "linux")]
const REGULAR: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
];
#[cfg(target_os = "linux")]
const BOLD: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
];

#[cfg(target_os = "macos")]
const REGULAR: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
];
#[cfg(target_os = "macos")]
const BOLD: &[&str] = &["/System/Library/Fonts/Supplemental/Arial Bold.ttf"];

fn read_first(candidates: &[&str]) -> Option<Vec<u8>> {
    candidates.iter().find_map(|path| {
        let bytes = std::fs::read(path).ok()?;
        if bytes.len() > 5_000 && bytes.starts_with(&[0x00, 0x01, 0x00, 0x00]) {
            Some(bytes)
        } else {
            None
        }
    })
}

pub fn system() -> Option<&'static FontSet> {
    CACHE
        .get_or_init(|| {
            let regular = read_first(REGULAR)?;
            let bold = read_first(BOLD);
            let name = if cfg!(target_os = "windows") {
                "SegoeUI"
            } else if cfg!(target_os = "macos") {
                "Arial"
            } else {
                "DejaVuSans"
            };
            Some(FontSet {
                regular,
                bold,
                name: name.to_string(),
            })
        })
        .as_ref()
}

/// Register the system font as egui's proportional family. A named `Bold`
/// family is added for headings and primary buttons.
pub fn install_ui(ctx: &egui::Context) {
    let Some(fonts) = system() else {
        return;
    };
    let mut definitions = FontDefinitions::default();
    definitions.font_data.insert(
        "q-regular".to_owned(),
        FontData::from_owned(fonts.regular.clone()).into(),
    );
    definitions
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "q-regular".to_owned());

    if let Some(bold) = &fonts.bold {
        definitions.font_data.insert(
            "q-bold".to_owned(),
            FontData::from_owned(bold.clone()).into(),
        );
        definitions.families.insert(
            FontFamily::Name("Bold".into()),
            vec!["q-bold".to_owned(), "q-regular".to_owned()],
        );
    }
    ctx.set_fonts(definitions);
}

/// Font bytes used when generating PDF files.
pub fn pdf_bytes() -> Option<&'static [u8]> {
    system().map(|fonts| fonts.regular.as_slice())
}

pub fn pdf_name() -> &'static str {
    system()
        .map(|fonts| fonts.name.as_str())
        .unwrap_or("Helvetica")
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("Bold".into())
}
