//! Minimal DOCX (Office Open XML) reader and writer.
//!
//! Reading extracts the paragraph text of `word/document.xml`; writing produces
//! a standards compliant package that Word, LibreOffice and Google Docs open
//! without complaints. Both directions are implemented with the `zip` crate
//! only - no 10 MB office suite dependency.

use crate::engine::text_util::{escape_xml, split_paragraphs};
use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Extract the plain text of a `.docx` file. Paragraphs are separated by `\n`.
pub fn extract_text(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Could not open DOCX: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Could not read DOCX archive: {e}"))?;
    let mut xml = String::new();
    {
        let mut entry = archive
            .by_name("word/document.xml")
            .map_err(|_| "Invalid DOCX: word/document.xml not found.".to_string())?;
        entry
            .read_to_string(&mut xml)
            .map_err(|e| format!("Could not read DOCX content: {e}"))?;
    }
    Ok(document_xml_to_text(&xml))
}

/// Very small WordprocessingML text extractor: understands `w:p`, `w:t`,
/// `w:tab` and `w:br`, ignores everything else (formatting, tables markers...).
fn document_xml_to_text(xml: &str) -> String {
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut in_text = false;
    let mut paragraph_open = false;

    while let Some(rel_start) = xml[cursor..].find('<') {
        let start = cursor + rel_start;
        if in_text && start > cursor {
            out.push_str(&crate::engine::text_util::decode_entities(
                &xml[cursor..start],
            ));
        }
        let Some(rel_end) = xml[start..].find('>') else {
            break;
        };
        let end = start + rel_end;
        let raw_tag = &xml[start + 1..end];
        let closing = raw_tag.starts_with('/');
        let self_closing = raw_tag.ends_with('/');
        let name = raw_tag
            .trim_start_matches('/')
            .trim_end_matches('/')
            .split([' ', '\t', '\r', '\n'])
            .next()
            .unwrap_or("");

        match name {
            "w:p" => {
                if closing {
                    if paragraph_open {
                        out.push('\n');
                        paragraph_open = false;
                    }
                } else if !self_closing {
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                    paragraph_open = true;
                }
            }
            "w:t" => {
                in_text = !closing && !self_closing;
            }
            "w:tab" => out.push('\t'),
            "w:br" | "w:cr" => out.push('\n'),
            _ => {}
        }
        cursor = end + 1;
    }

    normalize(&out)
}

fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0;
    for line in text.replace("\r\n", "\n").lines() {
        let trimmed = line.trim_end();
        if trimmed.trim().is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
            out.push('\n');
        } else {
            blank_run = 0;
            out.push_str(trimmed);
            out.push('\n');
        }
    }
    out.trim().to_string()
}

/// Create a `.docx` from plain text (one Word paragraph per text block).
pub fn write_docx(text: &str, output: &Path) -> Result<(), String> {
    let file = std::fs::File::create(output).map_err(|e| format!("Could not create DOCX: {e}"))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("[Content_Types].xml", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(CONTENT_TYPES.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("_rels/.rels", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(ROOT_RELS.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("word/document.xml", options)
        .map_err(|e| e.to_string())?;
    zip.write_all(document_xml(text).as_bytes())
        .map_err(|e| e.to_string())?;

    zip.finish()
        .map_err(|e| format!("Could not close DOCX: {e}"))?;
    Ok(())
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

fn document_xml(text: &str) -> String {
    let mut body = String::new();
    for block in split_paragraphs(text) {
        let mut paragraph = String::from("<w:p>");
        for (index, line) in block.lines().enumerate() {
            if index > 0 {
                paragraph.push_str("<w:r><w:br/></w:r>");
            }
            paragraph.push_str(&format!(
                "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                escape_xml(line)
            ));
        }
        paragraph.push_str("</w:p>");
        body.push_str(&paragraph);
    }
    if body.is_empty() {
        body.push_str("<w:p/>");
    }

    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:body>{body}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="1134" w:bottom="1134" w:left="1134"/></w:sectPr></w:body>
</w:document>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_paragraphs_from_word_xml() {
        let xml = r#"<w:document><w:body>
            <w:p><w:r><w:t>Merhaba</w:t></w:r><w:r><w:t xml:space="preserve"> dünya</w:t></w:r></w:p>
            <w:p><w:r><w:t>İkinci</w:t></w:r><w:r><w:br/></w:r><w:r><w:t>satır</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let text = document_xml_to_text(xml);
        assert!(text.contains("Merhaba dünya"));
        assert!(text.contains("İkinci"));
        assert!(text.contains("satır"));
    }

    #[test]
    fn docx_roundtrip() {
        let dir = std::env::temp_dir().join("qconv-docx-tests");
        let _ = std::fs::create_dir_all(&dir);
        let out = dir.join("roundtrip.docx");
        write_docx("Başlık\n\nİkinci paragraf & özel <karakterler>.", &out).unwrap();
        let text = extract_text(&out).unwrap();
        assert!(text.contains("Başlık"));
        assert!(text.contains("İkinci paragraf & özel <karakterler>."));
        let _ = std::fs::remove_file(&out);
    }
}
