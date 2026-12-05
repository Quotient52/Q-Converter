//! Conversion engine.
//!
//! The engine is completely UI independent: it takes a [`JobSpec`], performs a
//! single file conversion and reports progress through a callback. All heavy
//! work happens on worker threads created by the UI, therefore the interface
//! never blocks, no matter how big the file is.

pub mod archive_conv;
pub mod data_conv;
pub mod doc_conv;
pub mod docx;
pub mod html_md;
pub mod image_conv;
pub mod media_conv;
pub mod pdf_font;
pub mod pdf_writer;
pub mod text_util;

use crate::formats::{self, Category};
use crate::settings::Settings;
use std::path::{Path, PathBuf};

/// Progress callback. Receives a value between `0.0` and `1.0`.
pub type ProgressFn<'a> = &'a (dyn Fn(f32) + Sync);

#[derive(Clone, Debug)]
pub struct ConvertOptions {
    pub image_quality: u8,
    pub max_image_size: u32,
    pub audio_bitrate: u32,
    pub video_crf: u32,
    pub archive_level: u32,
    pub ffmpeg_path: Option<PathBuf>,
    pub overwrite: bool,
    /// When true, archives are extracted instead of re-packaged.
    pub archive_extract: bool,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            image_quality: 92,
            max_image_size: 0,
            audio_bitrate: 192,
            video_crf: 23,
            archive_level: 6,
            ffmpeg_path: None,
            overwrite: false,
            archive_extract: false,
        }
    }
}

impl From<&Settings> for ConvertOptions {
    fn from(s: &Settings) -> Self {
        Self {
            image_quality: s.image_quality.clamp(1, 100),
            max_image_size: s.max_image_size,
            audio_bitrate: s.audio_bitrate.clamp(32, 512),
            video_crf: s.video_crf.clamp(0, 51),
            archive_level: s.archive_level.clamp(1, 9),
            ffmpeg_path: s.ffmpeg_path.clone().map(PathBuf::from),
            overwrite: s.overwrite,
            archive_extract: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct JobSpec {
    pub input: PathBuf,
    pub output: PathBuf,
    pub options: ConvertOptions,
}

/// Convert a single file. Returns a human readable (Turkish) error message on
/// failure so the UI can show it verbatim.
pub fn run_job(spec: &JobSpec, progress: ProgressFn<'_>) -> Result<(), String> {
    if !spec.input.is_file() {
        return Err(format!("Dosya bulunamadı: {}", spec.input.display()));
    }

    let src_ext = formats::extension(&spec.input);
    let dst_ext = formats::extension(&spec.output);
    if src_ext.is_empty() {
        return Err("Dosyanın uzantısı yok, biçim belirlenemedi.".to_string());
    }

    if spec.options.archive_extract {
        if formats::ARCHIVE_SOURCE.contains(&src_ext.as_str()) {
            return archive_conv::extract(
                &spec.input,
                &spec.output,
                spec.options.archive_level,
                progress,
            );
        }
        return Err(
            "Arşiv çıkarma modu yalnızca ZIP, TAR ve GZ dosyaları için geçerlidir.".to_string(),
        );
    }

    let handler = formats::handler_for(&src_ext, &dst_ext).ok_or_else(|| {
        format!(
            "{} -> {} dönüşümü desteklenmiyor.",
            formats::label(&src_ext),
            formats::label(&dst_ext)
        )
    })?;

    if let Some(parent) = spec.output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Çıktı klasörü oluşturulamadı: {e}"))?;
        }
    }

    progress(0.02);
    let result = match handler {
        Category::Image => image_conv::convert(
            &spec.input,
            &spec.output,
            &src_ext,
            &dst_ext,
            &spec.options,
            progress,
        ),
        Category::Document => doc_conv::convert(
            &spec.input,
            &spec.output,
            &src_ext,
            &dst_ext,
            &spec.options,
            progress,
        ),
        Category::Data => {
            data_conv::convert(&spec.input, &spec.output, &src_ext, &dst_ext, progress)
        }
        Category::Media => {
            media_conv::convert(&spec.input, &spec.output, &dst_ext, &spec.options, progress)
        }
        Category::Archive => archive_conv::convert(
            &spec.input,
            &spec.output,
            &dst_ext,
            &src_ext,
            spec.options.archive_level,
            progress,
        ),
    };

    match result {
        Ok(()) => {
            progress(1.0);
            Ok(())
        }
        Err(err) => {
            // Never leave half written files behind.
            if spec.output.exists() {
                let _ = std::fs::remove_file(&spec.output);
            }
            Err(err)
        }
    }
}

/// Build a non-colliding output path.
///
/// `dir` = `None` writes next to the source file. When overwriting is disabled
/// an existing file results in `name (1).ext`, `name (2).ext`, ...
pub fn plan_output(input: &Path, dir: Option<&Path>, ext: &str, overwrite: bool) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output".to_string());
    let stem = strip_compound_stem(&stem);
    let base_dir = match dir {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => input.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
    };

    let filename = format!("{stem}.{ext}");
    let mut candidate = base_dir.join(&filename);
    if overwrite || !candidate.exists() {
        return candidate;
    }
    for n in 1..10_000 {
        candidate = base_dir.join(format!("{stem} ({n}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    candidate
}

fn strip_compound_stem(stem: &str) -> String {
    // `archive.tar.gz` has file_stem `archive.tar`, keep only `archive`.
    if let Some(rest) = stem.strip_suffix(".tar") {
        return rest.to_string();
    }
    stem.to_string()
}

/// Open a path in the system file manager (best effort).
pub fn reveal(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let target = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
        };
        let _ = std::process::Command::new("explorer").arg(target).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_paths_do_not_collide() {
        let dir = std::env::temp_dir().join("qconv-plan-test");
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("photo.png");
        std::fs::write(&src, b"x").unwrap();
        let first = plan_output(&src, Some(&dir), "webp", false);
        std::fs::write(&first, b"x").unwrap();
        let second = plan_output(&src, Some(&dir), "webp", false);
        assert_ne!(first, second);
        assert!(second
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("(1)"));
        let forced = plan_output(&src, Some(&dir), "webp", true);
        assert_eq!(forced, first);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compound_stem_is_cleaned() {
        let src = std::path::Path::new("C:/tmp/backup.tar.gz");
        let out = plan_output(src, Some(std::path::Path::new("C:/tmp")), "zip", true);
        assert_eq!(out.file_name().unwrap().to_string_lossy(), "backup.zip");
    }
}
