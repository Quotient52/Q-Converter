//! Document conversions: PDF, DOCX, TXT, Markdown and HTML.

use crate::engine::text_util::{md_to_plain, read_text, text_to_markdown};
use crate::engine::{docx, html_md, pdf_writer, ConvertOptions, ProgressFn};
use std::path::Path;

pub fn convert(
    src: &Path,
    dst: &Path,
    src_ext: &str,
    dst_ext: &str,
    _options: &ConvertOptions,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let title = src
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "Q-Converter".to_string());

    progress(0.1);

    match dst_ext {
        "txt" => {
            let text = extract_text(src, src_ext)?;
            progress(0.85);
            write_text(dst, &text)
        }
        "md" => {
            let markdown = if matches!(src_ext, "html" | "htm" | "xhtml") {
                html_md::html_to_markdown(&read_text(src)?)
            } else {
                text_to_markdown(&extract_text(src, src_ext)?)
            };
            progress(0.85);
            write_text(dst, &markdown)
        }
        "html" => {
            let body = match src_ext {
                "md" | "markdown" => html_md::markdown_to_html(&read_text(src)?),
                "html" | "htm" | "xhtml" => read_text(src)?,
                _ => html_md::text_to_html(&extract_text(src, src_ext)?),
            };
            progress(0.9);
            write_text(dst, &html_md::html_document(&title, &body))
        }
        "docx" => {
            let text = extract_text(src, src_ext)?;
            progress(0.8);
            docx::write_docx(&text, dst)
        }
        "pdf" => {
            let text = extract_text(src, src_ext)?;
            progress(0.8);
            pdf_writer::write_text_pdf(&text, &title, dst)
        }
        other => Err(format!("Document conversion to .{other} is not supported.")),
    }
}

/// Pull plain text out of any supported document type.
pub fn extract_text(src: &Path, src_ext: &str) -> Result<String, String> {
    match src_ext {
        "pdf" => {
            pdf_extract::extract_text(src).map_err(|e| format!("Could not extract PDF text: {e}"))
        }
        "docx" => docx::extract_text(src),
        "html" | "htm" | "xhtml" => Ok(html_md::html_to_text(&read_text(src)?)),
        "md" | "markdown" => Ok(md_to_plain(&read_text(src)?)),
        "rtf" => Ok(rtf_to_text(&read_text(src)?)),
        _ => read_text(src),
    }
}

fn write_text(dst: &Path, text: &str) -> Result<(), String> {
    std::fs::write(dst, text.as_bytes()).map_err(|e| format!("Could not write file: {e}"))
}

/// Extremely small RTF to text converter (control words, groups and escapes).
fn rtf_to_text(rtf: &str) -> String {
    let mut out = String::new();
    let mut chars = rtf.chars().peekable();
    let mut depth: i32 = 0;
    let mut skip_level: Option<i32> = None;
    let mut pending_group: Option<i32> = None;

    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                depth += 1;
                if skip_level.is_none() {
                    pending_group = Some(depth);
                }
            }
            '}' => {
                if let Some(level) = skip_level {
                    if depth <= level {
                        skip_level = None;
                    }
                }
                if pending_group == Some(depth) {
                    pending_group = None;
                }
                depth -= 1;
            }
            '\\' => {
                let mut word = String::new();
                while let Some(c) = chars.peek().copied() {
                    if c.is_ascii_alphabetic() {
                        word.push(c);
                        chars.next();
                    } else {
                        break;
                    }
                }
                let mut param = String::new();
                if chars.peek() == Some(&'-') {
                    param.push('-');
                    chars.next();
                }
                while let Some(c) = chars.peek().copied() {
                    if c.is_ascii_digit() {
                        param.push(c);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if chars.peek() == Some(&' ') {
                    chars.next();
                }
                if let Some(level) = pending_group {
                    if level == depth {
                        if is_metadata_destination(&word) {
                            skip_level = Some(depth);
                        }
                        pending_group = None;
                    }
                }
                if word.is_empty() {
                    if let Some(sym) = param.chars().next() {
                        match sym {
                            '\'' => {
                                let mut hex = String::new();
                                for _ in 0..2 {
                                    if let Some(h) = chars.next() {
                                        hex.push(h);
                                    }
                                }
                                if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                                    out.push(byte as char);
                                }
                            }
                            '\\' | '{' | '}' => out.push(sym),
                            _ => {}
                        }
                    }
                    continue;
                }
                if skip_level.is_some() {
                    continue;
                }
                match word.as_str() {
                    "par" | "line" | "sect" | "page" => out.push('\n'),
                    "tab" => out.push('\t'),
                    "emdash" => out.push('—'),
                    "endash" => out.push('–'),
                    "lquote" => out.push('‘'),
                    "rquote" => out.push('’'),
                    "ldblquote" => out.push('“'),
                    "rdblquote" => out.push('”'),
                    "u" => {
                        if let Ok(code) = param.parse::<i32>() {
                            let code = if code < 0 { code + 65536 } else { code };
                            if let Some(c) = char::from_u32(code as u32) {
                                out.push(c);
                            }
                            if let Some(pad) = chars.peek().copied() {
                                if pad != '\\' && pad != '{' && pad != '}' {
                                    chars.next();
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            '\r' | '\n' => {}
            other => {
                if pending_group == Some(depth) {
                    pending_group = None;
                }
                if skip_level.is_none() {
                    out.push(other);
                }
            }
        }
    }

    let mut normalized = String::with_capacity(out.len());
    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            normalized.push('\n');
        } else {
            if !normalized.is_empty() && !normalized.ends_with('\n') {
                normalized.push(' ');
            }
            normalized.push_str(trimmed);
        }
    }
    normalized.trim().to_string()
}

/// RTF destinations whose content is metadata, not document text.
fn is_metadata_destination(word: &str) -> bool {
    matches!(
        word,
        "fonttbl"
            | "colortbl"
            | "stylesheet"
            | "info"
            | "pict"
            | "object"
            | "header"
            | "footer"
            | "themedata"
            | "colorschememapping"
            | "datastore"
            | "latentstyles"
            | "listtable"
            | "listoverridetable"
            | "rsidtbl"
            | "generator"
            | "xmlnstbl"
            | "filetbl"
            | "revtbl"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtf_is_reduced_to_text() {
        let rtf =
            r"{\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0 Merhaba \b dünya\b0!\par İkinci satır\par}";
        let text = rtf_to_text(rtf);
        assert!(text.contains("Merhaba"));
        assert!(text.contains("İkinci satır"));
        assert!(!text.contains("Arial"));
    }

    #[test]
    fn txt_to_markdown_and_pdf() {
        let dir = std::env::temp_dir().join("qconv-doc-tests");
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("in.txt");
        std::fs::write(&src, "Birinci paragraf.\n\nİkinci paragraf.").unwrap();

        let opts = ConvertOptions::default();
        let md = dir.join("out.md");
        convert(&src, &md, "txt", "md", &opts, &|_| {}).unwrap();
        let content = std::fs::read_to_string(&md).unwrap();
        assert!(content.contains("Birinci paragraf."));

        let pdf = dir.join("out.pdf");
        convert(&src, &pdf, "txt", "pdf", &opts, &|_| {}).unwrap();
        assert!(std::fs::metadata(&pdf).unwrap().len() > 300);

        let docx = dir.join("out.docx");
        convert(&src, &docx, "txt", "docx", &opts, &|_| {}).unwrap();
        assert!(docx::extract_text(&docx).unwrap().contains("İkinci"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
