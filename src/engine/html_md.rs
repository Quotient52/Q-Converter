//! HTML <-> Markdown <-> plain text helpers.
//!
//! `pulldown-cmark` handles Markdown -> HTML (CommonMark compliant, fast).
//! The other direction uses a small tolerant tag scanner because real world
//! HTML is rarely well-formed XML and a strict parser would reject it.

use crate::engine::text_util::{decode_entities, escape_html};
use pulldown_cmark::{html, Options, Parser};

pub fn markdown_to_html(markdown: &str) -> String {
    let mut options = Options::empty();
    options.insert(Options::ENABLE_TABLES);
    options.insert(Options::ENABLE_STRIKETHROUGH);
    options.insert(Options::ENABLE_TASKLISTS);
    options.insert(Options::ENABLE_FOOTNOTES);
    let parser = Parser::new_ext(markdown, options);
    let mut out = String::new();
    html::push_html(&mut out, parser);
    out
}

/// Wrap an HTML fragment into a styled, self contained document.
pub fn html_document(title: &str, body: &str) -> String {
    let title = escape_html(title);
    format!(
        r#"<!DOCTYPE html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="Q-Converter">
<title>{title}</title>
<style>
  :root {{ color-scheme: light dark; }}
  body {{ margin: 0; padding: 48px 20px; background: #0f1115; color: #e7ecf3;
         font: 16px/1.7 "Segoe UI", system-ui, -apple-system, sans-serif; }}
  main {{ max-width: 820px; margin: 0 auto; background: #161a21; padding: 40px 44px;
          border-radius: 16px; box-shadow: 0 20px 60px rgba(0,0,0,.45); }}
  h1, h2, h3 {{ line-height: 1.25; color: #fff; }}
  h1 {{ font-size: 2rem; margin-top: 0; }}
  a {{ color: #6ea8ff; }}
  code {{ background: #0d1117; padding: .15em .4em; border-radius: 6px; font-size: .92em; }}
  pre {{ background: #0d1117; padding: 16px 18px; border-radius: 12px; overflow: auto; }}
  pre code {{ background: none; padding: 0; }}
  blockquote {{ margin: 1.2em 0; padding: .2em 1em; border-left: 3px solid #3b82f6; color: #b6c0cf; }}
  table {{ border-collapse: collapse; width: 100%; }}
  th, td {{ border: 1px solid #2a313c; padding: 8px 12px; text-align: left; }}
  img {{ max-width: 100%; height: auto; border-radius: 8px; }}
  hr {{ border: none; border-top: 1px solid #2a313c; margin: 2em 0; }}
  @media (prefers-color-scheme: light) {{
    body {{ background: #f3f5f9; color: #131720; }}
    main {{ background: #fff; box-shadow: 0 12px 40px rgba(15,23,42,.12); }}
    h1, h2, h3 {{ color: #0b1220; }}
    a {{ color: #1d4ed8; }}
    code, pre {{ background: #f1f3f7; }}
    th, td {{ border-color: #e2e8f0; }}
  }}
</style>
</head>
<body>
<main>
{body}
</main>
</body>
</html>
"#
    )
}

struct TagInfo<'a> {
    raw: &'a str,
    name: String,
    closing: bool,
    self_closing: bool,
}

fn parse_tag(raw: &str) -> TagInfo<'_> {
    let trimmed = raw.trim();
    let closing = trimmed.starts_with('/');
    let self_closing = trimmed.ends_with('/');
    let body = trimmed.trim_start_matches('/').trim_end_matches('/');
    let name_end = body
        .find(|c: char| c.is_whitespace() || c == '/')
        .unwrap_or(body.len());
    TagInfo {
        raw,
        name: body[..name_end]
            .trim_start_matches('/')
            .to_ascii_lowercase(),
        closing,
        self_closing,
    }
}

/// Convert HTML into readable Markdown, keeping the usual structure marks.
pub fn html_to_markdown(html_text: &str) -> String {
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut skip = 0usize;
    let mut lists: Vec<bool> = Vec::new();
    let mut link: Option<String> = None;
    let mut in_pre = false;

    while let Some(rel) = html_text[cursor..].find('<') {
        let start = cursor + rel;

        if skip == 0 {
            let chunk = &html_text[cursor..start];
            if !chunk.is_empty() {
                let decoded = decode_entities(chunk);
                if in_pre {
                    out.push_str(&decoded);
                } else {
                    let collapsed = collapse_ws(&decoded);
                    let trimmed = collapsed.trim();
                    if !trimmed.is_empty() {
                        if collapsed.starts_with(' ')
                            && !out.is_empty()
                            && !out.ends_with([' ', '\n'])
                        {
                            out.push(' ');
                        }
                        out.push_str(trimmed);
                        if collapsed.ends_with(' ') {
                            out.push(' ');
                        }
                    }
                }
            }
        }

        let Some(rel_end) = html_text[start..].find('>') else {
            break;
        };
        let end = start + rel_end;

        if html_text[start..].starts_with("<!--") {
            if let Some(close) = html_text[end..].find("-->") {
                cursor = end + close + 3;
                continue;
            }
        }

        let tag = parse_tag(&html_text[start + 1..end]);

        match tag.name.as_str() {
            "script" | "style" | "head" | "noscript" | "svg" | "template" => {
                if tag.closing {
                    skip = skip.saturating_sub(1);
                } else if !tag.self_closing {
                    skip += 1;
                }
            }
            _ if skip > 0 => {}
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                out.push_str("\n\n");
                if !tag.closing {
                    let level = tag.name[1..].parse::<usize>().unwrap_or(1);
                    out.push_str(&"#".repeat(level));
                    out.push(' ');
                }
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "aside" => {
                out.push_str("\n\n");
            }
            "br" => out.push_str("  \n"),
            "hr" => out.push_str("\n\n---\n\n"),
            "strong" | "b" => out.push_str("**"),
            "em" | "i" => out.push('*'),
            "del" | "s" | "strike" => out.push_str("~~"),
            "code" => out.push('`'),
            "pre" => {
                in_pre = !tag.closing;
                if tag.closing {
                    out.push_str("\n```\n\n");
                } else {
                    out.push_str("\n\n```\n");
                }
            }
            "blockquote" => {
                if tag.closing {
                    out.push_str("\n\n");
                } else {
                    out.push_str("\n\n> ");
                }
            }
            "a" => {
                if tag.closing {
                    if let Some(href) = link.take() {
                        if href.is_empty() {
                            out.push(']');
                        } else {
                            out.push_str(&format!("]({href})"));
                        }
                    }
                } else if let Some(href) = attr(tag.raw, "href") {
                    out.push('[');
                    link = Some(href);
                }
            }
            "img" => {
                let alt = attr(tag.raw, "alt").unwrap_or_default();
                let src = attr(tag.raw, "src").unwrap_or_default();
                out.push_str(&format!("\n\n![{alt}]({src})\n\n"));
            }
            "ul" | "ol" => {
                if tag.closing {
                    lists.pop();
                    out.push_str("\n");
                } else if !tag.self_closing {
                    lists.push(tag.name == "ol");
                    if !out.is_empty() && !out.ends_with('\n') {
                        out.push('\n');
                    }
                }
            }
            "li" => {
                if tag.closing {
                    out.push('\n');
                } else if *lists.last().unwrap_or(&false) {
                    out.push_str("\n1. ");
                } else {
                    out.push_str("\n- ");
                }
            }
            "tr" => out.push_str("|\n"),
            "td" | "th" => out.push_str("| "),
            _ => {}
        }

        cursor = end + 1;
    }

    if link.is_some() {
        out.push(']');
    }

    normalize_markdown(&out)
}

fn collapse_ws(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out
}

fn normalize_markdown(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut blank = 0;
    for line in text.replace('\r', "\n").lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
            lines.push(String::new());
        } else {
            blank = 0;
            lines.push(trimmed.to_string());
        }
    }
    lines.join("\n").trim().to_string() + "\n"
}

/// Strip all tags and return readable plain text.
pub fn html_to_text(html_text: &str) -> String {
    let mut out = String::new();
    let mut cursor = 0usize;
    let mut skip = 0usize;

    while let Some(rel) = html_text[cursor..].find('<') {
        let start = cursor + rel;
        if skip == 0 {
            let chunk = &html_text[cursor..start];
            if !chunk.is_empty() {
                out.push_str(&decode_entities(chunk));
            }
        }
        let Some(rel_end) = html_text[start..].find('>') else {
            break;
        };
        let end = start + rel_end;
        let tag = parse_tag(&html_text[start + 1..end]);

        match tag.name.as_str() {
            "script" | "style" | "head" | "noscript" | "svg" | "template" => {
                if tag.closing {
                    skip = skip.saturating_sub(1);
                } else if !tag.self_closing {
                    skip += 1;
                }
            }
            "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if !out.ends_with('\n') {
                    out.push('\n');
                }
            }
            _ => {}
        }
        cursor = end + 1;
    }
    if cursor < html_text.len() && skip == 0 {
        out.push_str(&decode_entities(&html_text[cursor..]));
    }

    let cleaned: Vec<String> = out
        .replace('\r', "\n")
        .lines()
        .map(|line| collapse_ws(line).trim().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    cleaned.join("\n")
}

/// Extract `name="value"` (or `name='value'`, `name=value`) from a raw tag body.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(pos) = lower[search_from..].find(name) {
        let idx = search_from + pos;
        let prev_ok = idx == 0
            || matches!(
                lower.as_bytes()[idx - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'"' | b'\''
            );
        let after = &tag[idx + name.len()..];
        let trimmed = after.trim_start();
        if prev_ok && trimmed.starts_with('=') {
            let rest = trimmed[1..].trim_start();
            if let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
                if let Some(end) = rest[1..].find(quote) {
                    return Some(rest[1..1 + end].to_string());
                }
            } else {
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        search_from = idx + name.len();
    }
    None
}

/// Escape plain text into simple HTML paragraphs.
pub fn text_to_html(text: &str) -> String {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|paragraph| {
            let inner = escape_html(paragraph.trim()).replace('\n', "<br>\n");
            format!("<p>{inner}</p>")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_roundtrip_to_html() {
        let html = markdown_to_html("# Başlık\n\n**kalın** ve [link](https://x.y)\n");
        assert!(html.contains("<h1>Başlık</h1>"));
        assert!(html.contains("<strong>kalın</strong>"));
        assert!(html.contains("href=\"https://x.y\""));
    }

    #[test]
    fn html_converts_to_markdown() {
        let html = r#"<html><head><style>p{color:red}</style></head><body>
            <h2>Başlık</h2>
            <p>Merhaba <strong>dünya</strong>, <a href="https://q.dev">link</a>.</p>
            <ul><li>bir</li><li>iki</li></ul>
            <script>alert(1)</script>
        </body></html>"#;
        let md = html_to_markdown(html);
        assert!(md.contains("## Başlık"), "md was:\n{md}");
        assert!(md.contains("Merhaba **dünya**"));
        assert!(md.contains("[link](https://q.dev)"));
        assert!(md.contains("- bir"));
        assert!(!md.contains("alert"));
        assert!(!md.contains("color:red"));
    }

    #[test]
    fn html_to_text_removes_markup() {
        let text = html_to_text("<p>Bir</p><p>İki <b>üç</b></p>");
        assert_eq!(text, "Bir\nİki üç");
    }

    #[test]
    fn attributes_are_parsed() {
        assert_eq!(
            attr(r#"a href="https://x.y" class="z""#, "href"),
            Some("https://x.y".to_string())
        );
        assert_eq!(attr("img src='a.png'", "src"), Some("a.png".to_string()));
        assert_eq!(attr("a name=x", "href"), None);
    }
}
