//! Structured data conversions.
//!
//! JSON <-> YAML <-> XML <-> CSV/TSV <-> Excel, all in pure Rust. Tables are
//! normalised through a simple [`Table`] type so every reader can feed every
//! writer.

use crate::engine::ProgressFn;
use calamine::{open_workbook_auto, Data, DataType, Reader};
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Fill empty header names and pad/truncate rows to the header width.
    fn normalize(&mut self) {
        for (index, name) in self.headers.iter_mut().enumerate() {
            if name.trim().is_empty() {
                *name = format!("kolon_{}", index + 1);
            }
        }
        let width = self.headers.len();
        for row in self.rows.iter_mut() {
            while row.len() < width {
                row.push(String::new());
            }
            row.truncate(width);
        }
    }
}

pub fn convert(
    src: &Path,
    dst: &Path,
    src_ext: &str,
    dst_ext: &str,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    progress(0.1);

    match (src_ext, dst_ext) {
        ("json", "yaml" | "yml") => {
            let value = read_json(src)?;
            let yaml = serde_yaml::to_string(&value)
                .map_err(|e| format!("Could not generate YAML: {e}"))?;
            write(dst, &yaml)
        }
        ("yaml" | "yml", "json") => {
            let raw = crate::engine::text_util::read_text(src)?;
            let yaml: serde_yaml::Value =
                serde_yaml::from_str(&raw).map_err(|e| format!("Could not read YAML: {e}"))?;
            let json = serde_json::to_string_pretty(&yaml_to_json(&yaml))
                .map_err(|e| format!("Could not generate JSON: {e}"))?;
            write(dst, &json)
        }
        ("json", "xml") => {
            let value = read_json(src)?;
            write(dst, &json_to_xml(&value))
        }
        ("xml", "json") => {
            let raw = crate::engine::text_util::read_text(src)?;
            let value = xml_to_json(&raw)?;
            write(
                dst,
                &serde_json::to_string_pretty(&value)
                    .map_err(|e| format!("Could not generate JSON: {e}"))?,
            )
        }
        ("json", "csv" | "tsv") => {
            let value = read_json(src)?;
            let table = json_to_table(&value)?;
            write(dst, &table_to_delimited(&table, delimiter_for(dst_ext)))
        }
        ("yaml" | "yml", "csv" | "tsv") => {
            let raw = crate::engine::text_util::read_text(src)?;
            let yaml: serde_yaml::Value =
                serde_yaml::from_str(&raw).map_err(|e| format!("Could not read YAML: {e}"))?;
            let table = json_to_table(&yaml_to_json(&yaml))?;
            write(dst, &table_to_delimited(&table, delimiter_for(dst_ext)))
        }
        ("csv" | "tsv", "json") => {
            let table = read_delimited(src, delimiter_for(src_ext))?;
            write(
                dst,
                &serde_json::to_string_pretty(&table_to_json(&table))
                    .map_err(|e| format!("Could not generate JSON: {e}"))?,
            )
        }
        ("csv" | "tsv", "yaml" | "yml") => {
            let table = read_delimited(src, delimiter_for(src_ext))?;
            let yaml = serde_yaml::to_string(&table_to_json(&table))
                .map_err(|e| format!("Could not generate YAML: {e}"))?;
            write(dst, &yaml)
        }
        ("csv", "tsv") | ("tsv", "csv") => {
            let table = read_delimited(src, delimiter_for(src_ext))?;
            write(dst, &table_to_delimited(&table, delimiter_for(dst_ext)))
        }
        ("xlsx" | "xls" | "xlsm" | "xlsb" | "ods", "csv" | "tsv") => {
            let table = read_spreadsheet(src)?;
            write(dst, &table_to_delimited(&table, delimiter_for(dst_ext)))
        }
        ("xlsx" | "xls" | "xlsm" | "xlsb" | "ods", "json") => {
            let table = read_spreadsheet(src)?;
            write(
                dst,
                &serde_json::to_string_pretty(&table_to_json(&table))
                    .map_err(|e| format!("Could not generate JSON: {e}"))?,
            )
        }
        ("xlsx" | "xls" | "xlsm" | "xlsb" | "ods", "yaml" | "yml") => {
            let table = read_spreadsheet(src)?;
            write(
                dst,
                &serde_yaml::to_string(&table_to_json(&table))
                    .map_err(|e| format!("Could not generate YAML: {e}"))?,
            )
        }
        ("csv" | "tsv" | "json" | "yaml" | "yml", "xlsx") => {
            let table = match src_ext {
                "json" => json_to_table(&read_json(src)?)?,
                "yaml" | "yml" => {
                    let raw = crate::engine::text_util::read_text(src)?;
                    let yaml: serde_yaml::Value = serde_yaml::from_str(&raw)
                        .map_err(|e| format!("Could not read YAML: {e}"))?;
                    json_to_table(&yaml_to_json(&yaml))?
                }
                ext => read_delimited(src, delimiter_for(ext))?,
            };
            progress(0.5);
            write_xlsx(&table, dst)
        }
        (a, b) => Err(format!("{a} -> {b} data conversion is not supported.")),
    }
}

fn write(dst: &Path, content: &str) -> Result<(), String> {
    std::fs::write(dst, content.as_bytes()).map_err(|e| format!("Could not write file: {e}"))
}

fn delimiter_for(ext: &str) -> char {
    match ext {
        "tsv" => '\t',
        _ => ',',
    }
}

fn read_json(src: &Path) -> Result<serde_json::Value, String> {
    let raw = crate::engine::text_util::read_text(src)?;
    serde_json::from_str(&raw).map_err(|e| format!("Could not read JSON: {e}"))
}

fn read_delimited(src: &Path, delimiter: char) -> Result<Table, String> {
    let raw = crate::engine::text_util::read_text(src)?;
    Ok(rows_to_table(parse_delimited(&raw, delimiter)))
}

fn rows_to_table(mut rows: Vec<Vec<String>>) -> Table {
    rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    if rows.is_empty() {
        return Table::default();
    }
    let headers = rows.remove(0);
    let mut table = Table { headers, rows };
    table.normalize();
    table
}

/// RFC 4180 style parser: quotes, doubled quotes and embedded newlines.
fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => in_quotes = true,
            c if c == delimiter => row.push(std::mem::take(&mut field)),
            '\r' | '\n' => {
                if ch == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn table_to_delimited(table: &Table, delimiter: char) -> String {
    let mut out = String::new();
    let mut write_row = |cells: &[String]| {
        let line: Vec<String> = cells
            .iter()
            .map(|cell| escape_delimited(cell, delimiter))
            .collect();
        out.push_str(&line.join(&delimiter.to_string()));
        out.push_str("\r\n");
    };
    write_row(&table.headers);
    for row in &table.rows {
        write_row(row);
    }
    out
}

fn escape_delimited(value: &str, delimiter: char) -> String {
    let needs_quotes = value.contains(delimiter)
        || value.contains('"')
        || value.contains('\n')
        || value.contains('\r');
    if needs_quotes {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn json_to_table(value: &serde_json::Value) -> Result<Table, String> {
    use serde_json::Value;
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                return Ok(Table::default());
            }
            if items.iter().all(|item| item.is_object()) {
                let mut headers: Vec<String> = Vec::new();
                for item in items {
                    if let Some(map) = item.as_object() {
                        for key in map.keys() {
                            if !headers.iter().any(|h| h == key) {
                                headers.push(key.clone());
                            }
                        }
                    }
                }
                let rows = items
                    .iter()
                    .map(|item| {
                        let map = item.as_object().cloned().unwrap_or_default();
                        headers
                            .iter()
                            .map(|header| map.get(header).map(scalar_to_string).unwrap_or_default())
                            .collect()
                    })
                    .collect();
                let mut table = Table { headers, rows };
                table.normalize();
                Ok(table)
            } else {
                let mut rows: Vec<Vec<String>> = Vec::new();
                for item in items {
                    match item {
                        Value::Array(cells) => {
                            rows.push(cells.iter().map(scalar_to_string).collect())
                        }
                        other => rows.push(vec![scalar_to_string(other)]),
                    }
                }
                let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                let headers = (1..=width).map(|i| format!("kolon_{i}")).collect();
                let mut table = Table { headers, rows };
                table.normalize();
                Ok(table)
            }
        }
        Value::Object(map) => {
            let headers: Vec<String> = map.keys().cloned().collect();
            let row = headers
                .iter()
                .map(|header| map.get(header).map(scalar_to_string).unwrap_or_default())
                .collect();
            Ok(Table {
                headers,
                rows: vec![row],
            })
        }
        _ => Err("JSON root must be an object or array.".to_string()),
    }
}

fn scalar_to_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn table_to_json(table: &Table) -> serde_json::Value {
    use serde_json::Value;
    let rows = table
        .rows
        .iter()
        .map(|row| {
            let mut map = serde_json::Map::new();
            for (index, header) in table.headers.iter().enumerate() {
                let raw = row.get(index).map(|s| s.as_str()).unwrap_or("");
                map.insert(header.clone(), json_cell(raw));
            }
            Value::Object(map)
        })
        .collect();
    Value::Array(rows)
}

fn json_cell(raw: &str) -> serde_json::Value {
    use serde_json::Value;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Value::Null;
    }
    if let Ok(int) = trimmed.parse::<i64>() {
        return Value::from(int);
    }
    if (trimmed.contains('.') || trimmed.contains('e') || trimmed.contains('E'))
        && trimmed.parse::<f64>().is_ok()
    {
        return Value::from(trimmed.parse::<f64>().unwrap_or(0.0));
    }
    if trimmed.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    Value::String(raw.to_string())
}

fn yaml_to_json(value: &serde_yaml::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        serde_yaml::Value::Null => Value::Null,
        serde_yaml::Value::Bool(b) => Value::Bool(*b),
        serde_yaml::Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Value::from(int)
            } else if let Some(uint) = number.as_u64() {
                Value::from(uint)
            } else {
                Value::from(number.as_f64().unwrap_or(0.0))
            }
        }
        serde_yaml::Value::String(text) => Value::String(text.clone()),
        serde_yaml::Value::Sequence(items) => {
            Value::Array(items.iter().map(yaml_to_json).collect())
        }
        serde_yaml::Value::Mapping(map) => {
            let mut object = serde_json::Map::new();
            for (key, item) in map {
                let key_string = match key {
                    serde_yaml::Value::String(text) => text.clone(),
                    other => serde_yaml::to_string(other)
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                };
                object.insert(key_string, yaml_to_json(item));
            }
            Value::Object(object)
        }
        serde_yaml::Value::Tagged(tagged) => yaml_to_json(&tagged.value),
    }
}

fn json_to_xml(value: &serde_json::Value) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match value {
        serde_json::Value::Object(map) if map.len() == 1 => {
            let (key, inner) = map.iter().next().unwrap();
            write_xml_element(&mut out, key, inner, 0);
        }
        _ => write_xml_element(&mut out, "root", value, 0),
    }
    out
}

fn write_xml_element(out: &mut String, name: &str, value: &serde_json::Value, depth: usize) {
    let indent = "  ".repeat(depth);
    let tag = sanitize_xml_name(name);
    match value {
        serde_json::Value::Object(map) => {
            if map.is_empty() {
                out.push_str(&format!("{indent}<{tag}/>\n"));
                return;
            }
            out.push_str(&format!("{indent}<{tag}>\n"));
            for (key, child) in map {
                write_xml_element(out, key, child, depth + 1);
            }
            out.push_str(&format!("{indent}</{tag}>\n"));
        }
        serde_json::Value::Array(items) => {
            out.push_str(&format!("{indent}<{tag}>\n"));
            for item in items {
                write_xml_element(out, "item", item, depth + 1);
            }
            out.push_str(&format!("{indent}</{tag}>\n"));
        }
        scalar => {
            let text = crate::engine::text_util::escape_html(&scalar_to_string(scalar));
            out.push_str(&format!("{indent}<{tag}>{text}</{tag}>\n"));
        }
    }
}

fn sanitize_xml_name(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        let ok = if index == 0 {
            ch.is_alphabetic() || ch == '_'
        } else {
            ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.'
        };
        out.push(if ok { ch } else { '_' });
    }
    if out.is_empty() || out.chars().next().map(|c| c.is_numeric()).unwrap_or(true) {
        out.insert(0, '_');
    }
    out
}

fn xml_to_json(raw: &str) -> Result<serde_json::Value, String> {
    use serde_json::Value;
    let document =
        roxmltree::Document::parse(raw).map_err(|e| format!("Could not parse XML: {e}"))?;
    let root = document.root_element();
    // Keep the root element name so JSON -> XML -> JSON round-trips.
    let mut map = serde_json::Map::new();
    map.insert(root.tag_name().name().to_string(), element_to_json(root));
    Ok(Value::Object(map))
}

fn element_to_json(node: roxmltree::Node) -> serde_json::Value {
    use serde_json::Value;
    let mut map = serde_json::Map::new();

    for attribute in node.attributes() {
        map.insert(
            format!("@{}", attribute.name()),
            Value::String(attribute.value().to_string()),
        );
    }

    let mut groups: Vec<(String, Vec<Value>)> = Vec::new();
    for child in node.children().filter(|c| c.is_element()) {
        let key = child.tag_name().name().to_string();
        let value = element_to_json(child);
        match groups.iter_mut().find(|(name, _)| *name == key) {
            Some((_, list)) => list.push(value),
            None => groups.push((key, vec![value])),
        }
    }

    let text: String = node
        .children()
        .filter(|c| c.is_text())
        .filter_map(|c| c.text())
        .collect::<String>()
        .trim()
        .to_string();

    for (key, mut list) in groups {
        let value = if list.len() == 1 {
            list.remove(0)
        } else {
            Value::Array(list)
        };
        map.insert(key, value);
    }

    if !text.is_empty() {
        if map.is_empty() {
            return Value::String(text);
        }
        map.insert("#text".to_string(), Value::String(text));
    }

    Value::Object(map)
}

fn read_spreadsheet(src: &Path) -> Result<Table, String> {
    let mut workbook =
        open_workbook_auto(src).map_err(|e| format!("Could not open spreadsheet: {e}"))?;
    let sheet_names = workbook.sheet_names().to_owned();
    let sheet = sheet_names
        .first()
        .cloned()
        .ok_or_else(|| "No worksheet found in the workbook.".to_string())?;
    let range = workbook
        .worksheet_range(&sheet)
        .map_err(|e| format!("Could not read worksheet: {e}"))?;

    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in range.rows() {
        rows.push(row.iter().map(cell_to_string).collect());
    }
    Ok(rows_to_table(rows))
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => format_number(*value),
        Data::Bool(value) => value.to_string(),
        Data::Error(error) => format!("{error:?}"),
        other => other.as_string().unwrap_or_default(),
    }
}

fn format_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        format!("{value}")
    }
}

fn write_xlsx(table: &Table, dst: &Path) -> Result<(), String> {
    use rust_xlsxwriter::Workbook;
    let mut workbook = Workbook::new();
    {
        let sheet = workbook.add_worksheet();
        let _ = sheet.set_name("Q-Converter");
        for (column, header) in table.headers.iter().enumerate() {
            sheet
                .write_string(0, column as u16, header.as_str())
                .map_err(|e| format!("Could not write Excel: {e}"))?;
        }
        for (row_index, row) in table.rows.iter().enumerate() {
            for (column, cell) in row.iter().enumerate() {
                let r = (row_index + 1) as u32;
                let c = column as u16;
                let trimmed = cell.trim();
                if !trimmed.is_empty() {
                    if let Ok(number) = trimmed.parse::<f64>() {
                        sheet
                            .write_number(r, c, number)
                            .map_err(|e| format!("Could not write Excel: {e}"))?;
                        continue;
                    }
                }
                sheet
                    .write_string(r, c, cell.as_str())
                    .map_err(|e| format!("Could not write Excel: {e}"))?;
            }
        }
    }
    workbook
        .save(dst)
        .map_err(|e| format!("Could not save Excel file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join("qconv-data-tests")
            .join(NEXT.fetch_add(1, Ordering::SeqCst).to_string());
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn csv_parser_handles_quotes() {
        let rows = parse_delimited("ad,not\n\"Ali, Veli\",\"çok \"\"iyi\"\"\"\n", ',');
        assert_eq!(rows[1][0], "Ali, Veli");
        assert_eq!(rows[1][1], "çok \"iyi\"");
    }

    #[test]
    fn csv_to_json_and_back() {
        let dir = workspace();
        let csv = dir.join("in.csv");
        std::fs::write(&csv, "ad,yas\nAli,30\nAyşe,28\n").unwrap();

        let json = dir.join("out.json");
        convert(&csv, &json, "csv", "json", &|_| {}).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(parsed[0]["ad"], "Ali");
        assert_eq!(parsed[1]["yas"], 28);

        let back = dir.join("back.csv");
        convert(&json, &back, "json", "csv", &|_| {}).unwrap();
        let text = std::fs::read_to_string(&back).unwrap();
        assert!(text.contains("ad,yas"));
        assert!(text.contains("Ayşe,28"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_yaml_roundtrip() {
        let dir = workspace();
        let json = dir.join("a.json");
        std::fs::write(
            &json,
            r#"{"isim":"Q-Converter","surum":1,"ozellikler":["hız","hafif"]}"#,
        )
        .unwrap();
        let yaml = dir.join("a.yaml");
        convert(&json, &yaml, "json", "yaml", &|_| {}).unwrap();
        let yaml_text = std::fs::read_to_string(&yaml).unwrap();
        assert!(yaml_text.contains("Q-Converter"));

        let back = dir.join("b.json");
        convert(&yaml, &back, "yaml", "json", &|_| {}).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&back).unwrap()).unwrap();
        assert_eq!(parsed["ozellikler"][1], "hafif");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_xml_roundtrip() {
        let dir = workspace();
        let json = dir.join("a.json");
        std::fs::write(&json, r#"{"kisi":{"ad":"Ali","yas":30}}"#).unwrap();
        let xml = dir.join("a.xml");
        convert(&json, &xml, "json", "xml", &|_| {}).unwrap();
        let xml_text = std::fs::read_to_string(&xml).unwrap();
        assert!(xml_text.contains("<kisi>"));
        assert!(xml_text.contains("<ad>Ali</ad>"));

        let back = dir.join("b.json");
        convert(&xml, &back, "xml", "json", &|_| {}).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&back).unwrap()).unwrap();
        assert_eq!(parsed["kisi"]["ad"], "Ali");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn csv_xlsx_roundtrip() {
        let dir = workspace();
        let csv = dir.join("tablo.csv");
        std::fs::write(&csv, "urun,fiyat\nKalem,12.5\nDefter,30\n").unwrap();
        let xlsx = dir.join("tablo.xlsx");
        convert(&csv, &xlsx, "csv", "xlsx", &|_| {}).unwrap();
        assert!(std::fs::metadata(&xlsx).unwrap().len() > 1000);

        let back = dir.join("geri.csv");
        convert(&xlsx, &back, "xlsx", "csv", &|_| {}).unwrap();
        let text = std::fs::read_to_string(&back).unwrap();
        assert!(text.contains("urun,fiyat"));
        assert!(text.contains("Kalem,12.5"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tsv_and_csv_are_interchangeable() {
        let dir = workspace();
        let tsv = dir.join("a.tsv");
        std::fs::write(&tsv, "ad\tnot\nAli\tiyi\n").unwrap();
        let csv = dir.join("a.csv");
        convert(&tsv, &csv, "tsv", "csv", &|_| {}).unwrap();
        assert!(std::fs::read_to_string(&csv).unwrap().contains("ad,not"));
        let yaml = dir.join("a.yaml");
        convert(&csv, &yaml, "csv", "yaml", &|_| {}).unwrap();
        assert!(std::fs::read_to_string(&yaml).unwrap().contains("Ali"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
