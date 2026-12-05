//! A tiny, dependency-free PDF writer.
//!
//! Q-Converter deliberately avoids a 30 MB PDF framework: for the document
//! conversions we only need paginated text (Helvetica, base-14) and single
//! image pages (JPEG passthrough). Both fit into ~250 lines and produce files
//! that every viewer accepts.
//!
//! Note: the base-14 fonts use WinAnsi encoding, so characters outside
//! Windows-1252 (e.g. `ş`, `ğ`, `ı`) are transliterated to their ASCII/French
//! equivalents. This is documented in the README.

use crate::engine::text_util::wrap_text;
use std::path::Path;

const PAGE_W: f64 = 595.0;
const PAGE_H: f64 = 842.0;
const MARGIN: f64 = 56.0;
const FONT_SIZE: f64 = 11.0;
const LEADING: f64 = 15.4;

/// Render plain text into a paginated A4 PDF.
pub fn write_text_pdf(text: &str, title: &str, output: &Path) -> Result<(), String> {
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut content: Vec<u8> = Vec::new();
    let mut y = PAGE_H - MARGIN - FONT_SIZE;

    open_text_block(&mut content, y);
    for line in layout_lines(text) {
        if y < MARGIN + FONT_SIZE {
            content.extend_from_slice(b"ET\n");
            pages.push(std::mem::take(&mut content));
            y = PAGE_H - MARGIN - FONT_SIZE;
            open_text_block(&mut content, y);
        }
        content.push(b'(');
        content.extend_from_slice(&to_winansi(&line));
        content.extend_from_slice(b") Tj\nT*\n");
        y -= LEADING;
    }
    content.extend_from_slice(b"ET\n");
    pages.push(content);

    let objects = build_page_objects(&pages, title);
    let bytes = assemble(&objects, 1);
    std::fs::write(output, bytes).map_err(|e| format!("PDF yazılamadı: {e}"))
}

fn open_text_block(out: &mut Vec<u8>, y: f64) {
    out.extend_from_slice(
        format!("BT\n/F1 {FONT_SIZE} Tf\n{LEADING} TL\n1 0 0 1 {MARGIN} {y:.2} Tm\n").as_bytes(),
    );
}

fn layout_lines(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for paragraph in normalized.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        for line in wrap_text(paragraph, 96) {
            lines.push(line);
        }
    }
    while lines.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines
}

fn build_page_objects(pages: &[Vec<u8>], title: &str) -> Vec<Vec<u8>> {
    let count = pages.len().max(1);
    let mut objects: Vec<Vec<u8>> = Vec::new();

    let mut kids = String::new();
    for i in 0..count {
        kids.push_str(&format!("{} 0 R ", 4 + i * 2));
    }

    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>").into_bytes());
    objects.push(
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    for i in 0..count {
        let content_id = 5 + i * 2;
        let page = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
             /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
        );
        objects.push(page.into_bytes());
        let empty: Vec<u8> = Vec::new();
        let content = pages.get(i).unwrap_or(&empty);
        objects.push(stream_object(content));
    }

    let info_id = 4 + count * 2;
    let info = format!(
        "<< /Title ({}) /Author (Quotient) /Creator (Q-Converter {}) /Producer (Q-Converter {}) >>",
        escape_title(title),
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_VERSION")
    );
    objects.push(info.into_bytes());
    let _ = info_id;

    objects
}

fn stream_object(content: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(content.len() + 64);
    body.extend_from_slice(format!("<< /Length {} >>\nstream\n", content.len()).as_bytes());
    body.extend_from_slice(content);
    body.extend_from_slice(b"\nendstream");
    body
}

fn escape_title(title: &str) -> String {
    let bytes = to_winansi(title);
    let mut out = String::new();
    for b in bytes {
        match b {
            b'(' | b')' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            b'\n' | b'\r' => out.push(' '),
            other => out.push(other as char),
        }
    }
    out
}

/// Write the object table plus a valid xref/trailer.
fn assemble(objects: &[Vec<u8>], root: u32) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }

    let info = objects.len();
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// Map a Rust string to Windows-1252 bytes, transliterating the Turkish
/// letters that WinAnsi cannot represent.
fn to_winansi(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'ş' | 'Ş' => out.push(if ch == 'Ş' { b'S' } else { b's' }),
            'ğ' | 'Ğ' => out.push(if ch == 'Ğ' { b'G' } else { b'g' }),
            'ı' => out.push(b'i'),
            'İ' => out.push(b'I'),
            '₺' => out.push(b'T'),
            '\t' => out.push(b' '),
            '\u{a0}' => out.push(b' '),
            '€' => out.push(0x80),
            '‚' => out.push(0x82),
            '„' => out.push(0x84),
            '…' => out.push(0x85),
            '†' => out.push(0x86),
            '‡' => out.push(0x87),
            '‰' => out.push(0x89),
            '‹' => out.push(0x8B),
            '‘' => out.push(0x91),
            '’' => out.push(0x92),
            '“' => out.push(0x93),
            '”' => out.push(0x94),
            '•' => out.push(0x95),
            '–' => out.push(0x96),
            '—' => out.push(0x97),
            '™' => out.push(0x99),
            '›' => out.push(0x9B),
            c if (c as u32) < 0x100 && !c.is_control() => out.push(c as u32 as u8),
            _ => out.push(b'?'),
        }
    }
    out
}

/// Render a single image (fit to A4, JPEG compressed) into a PDF.
pub fn write_image_pdf(image_path: &Path, quality: u8, output: &Path) -> Result<(), String> {
    let img = image::open(image_path).map_err(|e| format!("Görsel okunamadı: {e}"))?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    if w == 0 || h == 0 {
        return Err("Görsel boyutu geçersiz.".to_string());
    }

    let mut jpeg: Vec<u8> = Vec::new();
    {
        let mut encoder =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(1, 100));
        encoder
            .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("JPEG kodlanamadı: {e}"))?;
    }

    let avail_w = PAGE_W - MARGIN * 2.0;
    let avail_h = PAGE_H - MARGIN * 2.0;
    let scale = (avail_w / w as f64).min(avail_h / h as f64);
    let draw_w = w as f64 * scale;
    let draw_h = h as f64 * scale;
    let x = (PAGE_W - draw_w) / 2.0;
    let y = (PAGE_H - draw_h) / 2.0;
    let content = format!("q\n{draw_w:.2} 0 0 {draw_h:.2} {x:.2} {y:.2} cm\n/Im0 Do\nQ\n");

    let title = image_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
             /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>"
        )
        .into_bytes(),
        image_object(&jpeg, w, h),
        stream_object(content.as_bytes()),
        format!(
            "<< /Title ({}) /Author (Quotient) /Creator (Q-Converter {}) /Producer (Q-Converter {}) >>",
            escape_title(&title),
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_VERSION")
        )
        .into_bytes(),
    ];

    std::fs::write(output, assemble(&objects, 1)).map_err(|e| format!("PDF yazılamadı: {e}"))
}

fn image_object(jpeg: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut body = Vec::with_capacity(jpeg.len() + 160);
    body.extend_from_slice(
        format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        )
        .as_bytes(),
    );
    body.extend_from_slice(jpeg);
    body.extend_from_slice(b"\nendstream");
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join("qconv-pdf-tests")
            .join(NEXT.fetch_add(1, Ordering::SeqCst).to_string());
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn text_pdf_is_structurally_valid() {
        let dir = temp_dir();
        let out = dir.join("out.pdf");
        let body = "Q-Converter test\n\nİkinci paragraf şğüı.\n".repeat(120);
        write_text_pdf(&body, "Deneme", &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        assert!(String::from_utf8_lossy(&bytes).contains("/Type /Pages"));

        // xref offset must point at the "xref" keyword (byte offsets, not chars)
        let marker = b"startxref";
        let position = bytes
            .windows(marker.len())
            .rposition(|window| window == marker)
            .expect("startxref missing");
        let mut cursor = position + marker.len();
        while cursor < bytes.len() && !bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let mut end = cursor;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        let offset: usize = std::str::from_utf8(&bytes[cursor..end])
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(&bytes[offset..offset + 4], b"xref");

        // page count grows with the text length
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.matches("/Type /Page ").count() >= 3);
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn winansi_transliterates_turkish() {
        assert_eq!(to_winansi("şğİı"), b"sgIi".to_vec());
        assert_eq!(to_winansi("çok güzel"), b"\xE7ok g\xFCzel".to_vec());
    }

    #[test]
    fn image_pdf_embeds_jpeg() {
        let dir = temp_dir();
        let img_path = dir.join("dot.png");
        let mut img = image::RgbImage::new(32, 24);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([(x * 7) as u8, (y * 9) as u8, 180]);
        }
        img.save(&img_path).unwrap();
        let out = dir.join("dot.pdf");
        write_image_pdf(&img_path, 90, &out).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/DCTDecode"));
        assert!(text.contains("/Subtype /Image"));
        let _ = std::fs::remove_file(&img_path);
        let _ = std::fs::remove_file(&out);
    }
}
