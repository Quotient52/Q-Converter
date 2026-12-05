//! Small text helpers shared by the document/data converters.

use std::path::Path;

/// Read a text file, auto-detecting UTF-8 (with or without BOM), UTF-16 and
/// falling back to Windows-1254 (Turkish) for legacy files.
pub fn read_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read file: {e}"))?;
    Ok(decode_bytes(&bytes))
}

pub fn decode_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).to_string();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => decode_cp1254(bytes),
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let unit = if little_endian {
            u16::from_le_bytes([chunk[0], chunk[1]])
        } else {
            u16::from_be_bytes([chunk[0], chunk[1]])
        };
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

/// Windows-1254 (Turkish) decoder. Identical to Windows-1252 except the six
/// Turkish letters at 0xD0, 0xDD, 0xDE, 0xF0, 0xFD, 0xFE.
pub fn decode_cp1254(bytes: &[u8]) -> String {
    const HIGH: [char; 32] = [
        '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}',
        '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0x80..=0x9F => HIGH[(b - 0x80) as usize],
            0xD0 => 'Ğ',
            0xDD => 'İ',
            0xDE => 'Ş',
            0xF0 => 'ğ',
            0xFD => 'ı',
            0xFE => 'ş',
            other => other as char,
        };
        out.push(ch);
    }
    out
}

pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// Same escaping rules as [`escape_html`]; kept as a named alias because the
/// DOCX/XML writers read better that way.
pub fn escape_xml(text: &str) -> String {
    escape_html(text)
}

pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(end) = after.find(';').filter(|e| *e <= 10) {
            let entity = &after[1..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "hellip" => Some('…'),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "rsquo" => Some('’'),
                "lsquo" => Some('‘'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                other => {
                    if let Some(hex) = other
                        .strip_prefix("#x")
                        .or_else(|| other.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                    } else if let Some(dec) = other.strip_prefix('#') {
                        dec.parse::<u32>().ok().and_then(char::from_u32)
                    } else {
                        None
                    }
                }
            };
            match decoded {
                Some(ch) => {
                    out.push(ch);
                    rest = &after[end + 1..];
                    continue;
                }
                None => {
                    out.push('&');
                    rest = &after[1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

/// Break a paragraph into lines of at most `width` characters (word wrap).
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(8);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let word_len = word.chars().count();
        let fits = !current.is_empty() && current.chars().count() + 1 + word_len <= width;
        if fits {
            current.push(' ');
            current.push_str(word);
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        if word_len <= width {
            current.push_str(word);
        } else {
            let mut chunk = String::new();
            for ch in word.chars() {
                chunk.push(ch);
                if chunk.chars().count() == width {
                    lines.push(std::mem::take(&mut chunk));
                }
            }
            current = chunk;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Strip the most common Markdown marks so Markdown can become plain text.
pub fn md_to_plain(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines() {
        let trimmed = line.trim_start();
        let mut text = trimmed.to_string();
        for _ in 0..6 {
            if let Some(rest) = text.strip_prefix('#') {
                text = rest.trim_start().to_string();
            } else {
                break;
            }
        }
        if let Some(rest) = text.strip_prefix('>') {
            text = rest.trim_start().to_string();
        }
        if let Some(rest) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
            text = format!("• {rest}");
        }
        let cleaned = strip_inline_marks(&text);
        out.push_str(cleaned.trim_end());
        out.push('\n');
    }
    out
}

fn strip_inline_marks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '!' if chars.peek() == Some(&'[') => {
                chars.next();
                let mut alt = String::new();
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    alt.push(c);
                }
                if chars.peek() == Some(&'(') {
                    chars.next();
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
                out.push_str(&alt);
            }
            '[' => {
                let mut label = String::new();
                for c in chars.by_ref() {
                    if c == ']' {
                        break;
                    }
                    label.push(c);
                }
                let mut url = String::new();
                if chars.peek() == Some(&'(') {
                    chars.next();
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                        url.push(c);
                    }
                }
                if label.is_empty() {
                    out.push_str(&url);
                } else if url.is_empty() || url == label {
                    out.push_str(&label);
                } else {
                    out.push_str(&format!("{label} ({url})"));
                }
            }
            '*' | '_' | '`' | '~' => {}
            other => out.push(other),
        }
    }
    out
}

/// Turn a plain text block into simple Markdown (one paragraph per block).
pub fn text_to_markdown(text: &str) -> String {
    let mut out = String::new();
    for block in split_paragraphs(text) {
        let part = block.trim();
        if part.is_empty() {
            continue;
        }
        out.push_str(part);
        out.push_str("\n\n");
    }
    out.trim_end().to_string() + "\n"
}

pub fn split_paragraphs(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut blocks: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in normalized.lines() {
        if line.trim().is_empty() {
            if !current.trim().is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
        }
    }
    if !current.trim().is_empty() {
        blocks.push(current);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_turkish_cp1254() {
        let bytes = [0x54, 0xFC, 0x72, 0x6B, 0xE7, 0x65, 0x20, 0xFE, 0x61, 0xF0];
        assert_eq!(decode_cp1254(&bytes), "Türkçe şağ");
    }

    #[test]
    fn wraps_long_lines() {
        let lines = wrap_text("kısa bir cümle burada duruyor ve uzatılıyor", 12);
        assert!(lines.iter().all(|l| l.chars().count() <= 12));
        assert!(lines.len() >= 3);
    }

    #[test]
    fn markdown_marks_are_stripped() {
        let md = "# Başlık\n\n- madde **kalın** ve [link](https://x.y)\n";
        let plain = md_to_plain(md);
        assert!(plain.contains("Başlık"));
        assert!(plain.contains("• madde kalın"));
        assert!(plain.contains("link (https://x.y)"));
        assert!(!plain.contains("**"));
    }

    #[test]
    fn human_sizes_look_right() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
    }

    #[test]
    fn entities_are_decoded() {
        assert_eq!(decode_entities("A &amp; B &#350;"), "A & B Ş");
    }
}
