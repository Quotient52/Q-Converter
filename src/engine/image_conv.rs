//! Image conversion: decode -> optional resize -> encode.
//!
//! * SVG is rasterised with `resvg` (pure Rust, no browser engine).
//! * Everything else uses the `image` crate (PNG, JPEG, WEBP, GIF, BMP, TIFF,
//!   ICO, TGA, PNM, QOI).
//! * Raster -> SVG wraps the PNG into a base64 `<image>` so the result is a
//!   valid, resolution independent SVG document (no fake vectorisation).

use crate::engine::pdf_writer;
use crate::engine::{ConvertOptions, ProgressFn};
use base64::Engine as _;
use image::{DynamicImage, ExtendedColorType, ImageFormat};
use std::io::Cursor;
use std::path::Path;

pub fn convert(
    src: &Path,
    dst: &Path,
    src_ext: &str,
    dst_ext: &str,
    options: &ConvertOptions,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    if dst_ext == "pdf" {
        progress(0.35);
        return pdf_writer::write_image_pdf(src, options.image_quality, dst);
    }

    let image = if src_ext == "svg" {
        rasterize_svg(src, options.max_image_size)?
    } else {
        image::open(src).map_err(|e| format!("Could not read image: {e}"))?
    };
    progress(0.55);

    let image = apply_resize(image, options.max_image_size);
    progress(0.75);

    if dst_ext == "svg" {
        return wrap_as_svg(&image, dst);
    }

    encode(image, dst, dst_ext, options.image_quality)?;
    progress(0.98);
    Ok(())
}

fn rasterize_svg(path: &Path, max_size: u32) -> Result<DynamicImage, String> {
    let data = std::fs::read(path).map_err(|e| format!("Could not read SVG: {e}"))?;
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&data, &options)
        .map_err(|e| format!("Could not parse SVG: {e}"))?;

    let size = tree.size();
    let base_w = size.width().max(1.0);
    let base_h = size.height().max(1.0);
    let target = if max_size > 0 {
        max_size as f32
    } else {
        base_w.max(1024.0)
    };
    let scale = (target / base_w).min(engine_limit() / base_h);
    let width = (base_w * scale).round().clamp(1.0, 16_384.0) as u32;
    let height = (base_h * scale).round().clamp(1.0, 16_384.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "SVG dimensions are too large.".to_string())?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );

    let buffer = pixmap.take();
    let raster = image::RgbaImage::from_raw(width, height, buffer)
        .ok_or_else(|| "Could not rasterize SVG.".to_string())?;
    Ok(DynamicImage::ImageRgba8(raster))
}

fn engine_limit() -> f32 {
    16_384.0
}

fn apply_resize(image: DynamicImage, max_size: u32) -> DynamicImage {
    if max_size == 0 {
        return image;
    }
    let (w, h) = (image.width(), image.height());
    if w <= max_size && h <= max_size {
        return image;
    }
    let ratio = (max_size as f32 / w as f32).min(max_size as f32 / h as f32);
    let new_w = (w as f32 * ratio).round().max(1.0) as u32;
    let new_h = (h as f32 * ratio).round().max(1.0) as u32;
    image.resize_exact(new_w, new_h, image::imageops::FilterType::Lanczos3)
}

fn encode(image: DynamicImage, dst: &Path, ext: &str, quality: u8) -> Result<(), String> {
    match ext {
        "jpg" | "jpeg" | "jpe" | "jfif" => encode_jpeg(&image, dst, quality),
        "ico" => {
            let fitted = fit_within(image.to_rgba8(), 256);
            fitted
                .save_with_format(dst, ImageFormat::Ico)
                .map_err(|e| format!("Could not write ICO: {e}"))
        }
        "gif" => {
            let file =
                std::fs::File::create(dst).map_err(|e| format!("Could not open file: {e}"))?;
            let mut encoder = image::codecs::gif::GifEncoder::new(file);
            encoder
                .encode_frame(image::Frame::new(image.to_rgba8()))
                .map_err(|e| format!("Could not write GIF: {e}"))
        }
        other => {
            let format = ImageFormat::from_extension(other).ok_or_else(|| {
                format!("{} output is not supported.", crate::formats::label(other))
            })?;
            image
                .save_with_format(dst, format)
                .map_err(|e| format!("Could not write image: {e}"))
        }
    }
}

fn encode_jpeg(image: &DynamicImage, dst: &Path, quality: u8) -> Result<(), String> {
    use std::io::Write;
    let rgb = image.to_rgb8();
    let file = std::fs::File::create(dst).map_err(|e| format!("Could not open file: {e}"))?;
    let mut writer = std::io::BufWriter::new(file);
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality.clamp(1, 100));
    encoder
        .encode(
            rgb.as_raw(),
            rgb.width(),
            rgb.height(),
            ExtendedColorType::Rgb8,
        )
        .map_err(|e| format!("Could not encode JPEG: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("Could not write JPEG: {e}"))
}

fn fit_within(image: image::RgbaImage, max: u32) -> image::RgbaImage {
    let (w, h) = image.dimensions();
    if w <= max && h <= max {
        return image;
    }
    let ratio = (max as f32 / w as f32).min(max as f32 / h as f32);
    let nw = (w as f32 * ratio).round().max(1.0) as u32;
    let nh = (h as f32 * ratio).round().max(1.0) as u32;
    image::imageops::resize(&image, nw, nh, image::imageops::FilterType::Lanczos3)
}

/// Embed the raster as base64 PNG inside a real SVG document.
fn wrap_as_svg(image: &DynamicImage, dst: &Path) -> Result<(), String> {
    let mut png: Vec<u8> = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|e| format!("Could not create PNG: {e}"))?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    let (w, h) = (image.width(), image.height());
    let svg = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
     width="{w}" height="{h}" viewBox="0 0 {w} {h}">
  <title>Q-Converter export</title>
  <image width="{w}" height="{h}" xlink:href="data:image/png;base64,{encoded}"/>
</svg>
"#
    );
    std::fs::write(dst, svg).map_err(|e| format!("Could not write SVG: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join("qconv-image-tests")
            .join(NEXT.fetch_add(1, Ordering::SeqCst).to_string());
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn sample_png(path: &Path) {
        let mut img = image::RgbaImage::new(200, 120);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgba([(x % 256) as u8, (y * 2 % 256) as u8, 200, 255]);
        }
        img.save(path).unwrap();
    }

    #[test]
    fn converts_to_every_raster_format() {
        let dir = workspace();
        let src = dir.join("sample.png");
        sample_png(&src);
        let options = ConvertOptions::default();

        for target in ["jpg", "webp", "bmp", "gif", "tiff", "ico", "tga"] {
            let dst = dir.join(format!("out.{target}"));
            convert(&src, &dst, "png", target, &options, &|_| {})
                .unwrap_or_else(|e| panic!("png -> {target} failed: {e}"));
            assert!(
                std::fs::metadata(&dst).unwrap().len() > 100,
                "{target} too small"
            );
            let reopened = image::open(&dst);
            assert!(
                reopened.is_ok(),
                "{target} not readable: {:?}",
                reopened.err()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn raster_to_svg_wraps_png() {
        let dir = workspace();
        let src = dir.join("wrapped.png");
        sample_png(&src);
        let dst = dir.join("out.svg");
        convert(
            &src,
            &dst,
            "png",
            "svg",
            &ConvertOptions::default(),
            &|_| {},
        )
        .unwrap();
        let svg = std::fs::read_to_string(&dst).unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("data:image/png;base64,"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn svg_is_rasterised() {
        let dir = workspace();
        let src = dir.join("logo.svg");
        std::fs::write(
            &src,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64">
                 <rect width="64" height="64" fill="#3b82f6"/>
                 <circle cx="32" cy="32" r="18" fill="#ffffff"/>
               </svg>"##,
        )
        .unwrap();
        let dst = dir.join("logo.png");
        convert(
            &src,
            &dst,
            "svg",
            "png",
            &ConvertOptions::default(),
            &|_| {},
        )
        .unwrap();
        let img = image::open(&dst).unwrap();
        assert_eq!(img.width(), 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resize_limits_longest_edge() {
        let dir = workspace();
        let src = dir.join("big.png");
        sample_png(&src);
        let dst = dir.join("small.png");
        let options = ConvertOptions {
            max_image_size: 64,
            ..ConvertOptions::default()
        };
        convert(&src, &dst, "png", "png", &options, &|_| {}).unwrap();
        let img = image::open(&dst).unwrap();
        assert!(img.width() <= 64 && img.height() <= 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_to_pdf_works() {
        let dir = workspace();
        let src = dir.join("pdf.png");
        sample_png(&src);
        let dst = dir.join("img.pdf");
        convert(
            &src,
            &dst,
            "png",
            "pdf",
            &ConvertOptions::default(),
            &|_| {},
        )
        .unwrap();
        let bytes = std::fs::read(&dst).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
