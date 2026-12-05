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
///
/// Uses the embedded system TrueType font (Type0/Identity-H) so Turkish and
/// other Unicode characters are written correctly. If no system font is
/// available the old WinAnsi/Helvetica path is used as a fallback.
pub fn write_text_pdf(text: &str, title: &str, output: &Path) -> Result<(), String> {
    if let Some(bytes) = crate::fonts::pdf_bytes() {
        if let Some(font) = crate::engine::pdf_font::PdfFont::load(bytes, crate::fonts::pdf_name())
        {
            return write_text_pdf_embedded(text, title, output, &font);
        }
    }
    write_text_pdf_legacy(text, title, output)
}

fn write_text_pdf_legacy(text: &str, title: &str, output: &Path) -> Result<(), String> {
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
    std::fs::write(output, bytes).map_err(|e| format!("Could not write PDF: {e}"))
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

fn write_text_pdf_embedded(
    text: &str,
    title: &str,
    output: &Path,
    font: &crate::engine::pdf_font::PdfFont,
) -> Result<(), String> {
    const SIZE: f32 = 10.5;
    const LEADING: f32 = 15.0;

    let max_width = (PAGE_W - 2.0 * MARGIN) as f32;
    let lines = layout_embedded(text, font, SIZE, max_width);
    let ascent = font.ascent_1000() as f32 * SIZE / 1000.0;
    let max_lines = (((PAGE_H - 2.0 * MARGIN) as f32 - SIZE) / LEADING)
        .floor()
        .max(1.0) as usize;

    let mut pages: Vec<Vec<u8>> = Vec::new();
    let mut used: Vec<u16> = Vec::new();

    for chunk in lines.chunks(max_lines) {
        let mut content = String::from("BT\n");
        content.push_str(&format!("/F1 {SIZE} Tf\n"));
        let mut y = PAGE_H - MARGIN - ascent as f64;
        for line in chunk {
            let hex = font.encode(line);
            for ch in line.chars() {
                used.push(font.gid(ch));
            }
            if !hex.is_empty() {
                content.push_str(&format!("1 0 0 1 {MARGIN} {y:.2} Tm <{hex}> Tj\n"));
            }
            y -= LEADING as f64;
        }
        content.push_str("ET\n");
        pages.push(content.into_bytes());
    }
    if pages.is_empty() {
        pages.push(b"BT ET\n".to_vec());
    }

    let objects = embedded_objects(&pages, font, &used, text, title);
    std::fs::write(output, assemble(&objects, 1)).map_err(|e| format!("Could not write PDF: {e}"))
}

fn layout_embedded(
    text: &str,
    font: &crate::engine::pdf_font::PdfFont,
    size: f32,
    max_width: f32,
) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for paragraph in normalized.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if font.line_width(&candidate, size) <= max_width {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            if font.line_width(word, size) <= max_width {
                current = word.to_string();
            } else {
                let mut chunk = String::new();
                for ch in word.chars() {
                    chunk.push(ch);
                    if font.line_width(&chunk, size) > max_width {
                        chunk.pop();
                        lines.push(std::mem::take(&mut chunk));
                        chunk.push(ch);
                    }
                }
                current = chunk;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    while lines.last().map(|line| line.is_empty()).unwrap_or(false) {
        lines.pop();
    }
    lines
}

fn embedded_objects(
    pages: &[Vec<u8>],
    font: &crate::engine::pdf_font::PdfFont,
    used: &[u16],
    text: &str,
    title: &str,
) -> Vec<Vec<u8>> {
    let count = pages.len().max(1);
    let mut objects: Vec<Vec<u8>> = Vec::new();

    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());

    let mut kids = String::new();
    for index in 0..count {
        kids.push_str(&format!("{} 0 R ", 8 + index * 2));
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>").into_bytes());

    let name = font.name.clone();
    objects.push(
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
             /DescendantFonts [4 0 R] /ToUnicode 7 0 R >>"
        )
        .into_bytes(),
    );

    let bbox = font.bbox_1000();
    objects.push(
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor 5 0 R /DW 1000 /W {} /CIDToGIDMap /Identity >>",
            font.widths_array(used)
        )
        .into_bytes(),
    );

    objects.push(
        format!(
            "<< /Type /FontDescriptor /FontName /{name} /Flags 32 \
             /FontBBox [{} {} {} {}] /ItalicAngle 0 /Ascent {} /Descent {} \
             /CapHeight {} /StemV 80 /MissingWidth 500 /FontFile2 6 0 R >>",
            bbox[0],
            bbox[1],
            bbox[2],
            bbox[3],
            font.ascent_1000(),
            font.descent_1000(),
            font.ascent_1000()
        )
        .into_bytes(),
    );

    let mut font_file = format!(
        "<< /Length {} /Length1 {} >>\nstream\n",
        font.data.len(),
        font.data.len()
    )
    .into_bytes();
    font_file.extend_from_slice(&font.data);
    font_file.extend_from_slice(b"\nendstream");
    objects.push(font_file);

    objects.push(stream_object(&tounicode_stream(font, text)));

    for (index, content) in pages.iter().enumerate() {
        let content_id = 9 + index * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
                 /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        objects.push(stream_object(content));
    }

    let producer = format!("Q-Converter {}", env!("CARGO_PKG_VERSION"));
    let info = format!(
        "<< /Title {} /Author {} /Creator {} /Producer {} >>",
        pdf_string(title),
        pdf_string("Quotient"),
        pdf_string(&producer),
        pdf_string(&producer)
    );
    objects.push(info.into_bytes());

    objects
}

fn tounicode_stream(font: &crate::engine::pdf_font::PdfFont, text: &str) -> Vec<u8> {
    use std::collections::BTreeMap;
    let mut map: BTreeMap<u16, u32> = BTreeMap::new();
    for ch in text.chars() {
        let code = ch as u32;
        if code <= 0xFFFF {
            let gid = font.gid(ch);
            if gid != 0 {
                map.insert(gid, code);
            }
        }
    }

    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(u16, u32)> = map.into_iter().collect();
    for chunk in entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (gid, code) in chunk {
            out.push_str(&format!("<{gid:04X}> <{code:04X}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out.into_bytes()
}

fn pdf_string(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        out.push_str(&format!("{unit:04X}"));
    }
    out.push('>');
    out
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

    let producer = format!("Q-Converter {}", env!("CARGO_PKG_VERSION"));
    let info = format!(
        "<< /Title {} /Author {} /Creator {} /Producer {} >>",
        pdf_string(title),
        pdf_string("Quotient"),
        pdf_string(&producer),
        pdf_string(&producer)
    );
    objects.push(info.into_bytes());

    objects
}

fn stream_object(content: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(content.len() + 64);
    body.extend_from_slice(format!("<< /Length {} >>\nstream\n", content.len()).as_bytes());
    body.extend_from_slice(content);
    body.extend_from_slice(b"\nendstream");
    body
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
    let img = image::open(image_path).map_err(|e| format!("Could not read image: {e}"))?;
    let rgb = img.to_rgb8();
    let (w, h) = (rgb.width(), rgb.height());
    if w == 0 || h == 0 {
        return Err("Image size is invalid.".to_string());
    }

    let mut jpeg: Vec<u8> = Vec::new();
    {
        let mut encoder =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality.clamp(1, 100));
        encoder
            .encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("Could not encode JPEG: {e}"))?;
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
        {
            let producer = format!("Q-Converter {}", env!("CARGO_PKG_VERSION"));
            format!(
                "<< /Title {} /Author {} /Creator {} /Producer {} >>",
                pdf_string(&title),
                pdf_string("Quotient"),
                pdf_string(&producer),
                pdf_string(&producer)
            )
            .into_bytes()
        },
    ];

    std::fs::write(output, assemble(&objects, 1)).map_err(|e| format!("Could not write PDF: {e}"))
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
    fn turkish_text_roundtrip_through_pdf() {
        if crate::fonts::pdf_bytes().is_none() {
            return; // no system font available (rare); fallback path tested below
        }
        let dir = temp_dir();
        let out = dir.join("turkce.pdf");
        write_text_pdf(
            "Şişli'de güneşli bir gün. Türkçe karakterler: ş ğ ı İ ö ü ç\n\nİkinci paragraf: ĞÜŞİÖÇ.",
            "Türkçe Başlık",
            &out,
        )
        .unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let header = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
        assert!(header.contains("/Type0"), "header: {header}");
        let extracted = pdf_extract::extract_text(&out).unwrap();
        assert!(extracted.contains("Şişli"), "extracted: {extracted}");
        assert!(extracted.contains("ğ ı İ"), "extracted: {extracted}");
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
