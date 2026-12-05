//! Minimal TrueType parser for PDF embedding (Type0 / Identity-H).
//!
//! Only what Q-Converter needs: table lookup, `cmap` (format 4/12), `hmtx`
//! advances and the metrics required by a PDF font descriptor. The whole font
//! file is embedded (no subsetting), so every glyph - including Turkish - is
//! available.

pub struct PdfFont {
    pub data: Vec<u8>,
    pub name: String,
    pub units_per_em: u16,
    pub ascent: i16,
    pub descent: i16,
    bbox: [i16; 4],
    cmap: Vec<(u32, u16)>,
    advances: Vec<u16>,
}

pub(crate) fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes([
        *data.get(offset)?,
        *data.get(offset + 1)?,
    ]))
}

pub(crate) fn i16_at(data: &[u8], offset: usize) -> Option<i16> {
    Some(i16::from_be_bytes([
        *data.get(offset)?,
        *data.get(offset + 1)?,
    ]))
}

pub(crate) fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes([
        *data.get(offset)?,
        *data.get(offset + 1)?,
        *data.get(offset + 2)?,
        *data.get(offset + 3)?,
    ]))
}

fn table(data: &[u8], tag: &[u8; 4]) -> Option<usize> {
    let count = u16_at(data, 4)? as usize;
    for index in 0..count {
        let record = 12 + index * 16;
        if data.get(record..record + 4)? == tag {
            let offset = u32_at(data, record + 8)? as usize;
            let length = u32_at(data, record + 12)? as usize;
            if offset < data.len() && offset + length <= data.len() {
                return Some(offset);
            }
        }
    }
    None
}

impl PdfFont {
    pub fn load(data: &[u8], name: &str) -> Option<Self> {
        let head = table(data, b"head")?;
        let hhea = table(data, b"hhea")?;
        let maxp = table(data, b"maxp")?;
        let hmtx = table(data, b"hmtx")?;

        let units_per_em = u16_at(data, head + 18)?;
        if units_per_em == 0 {
            return None;
        }
        let bbox = [
            i16_at(data, head + 36)?,
            i16_at(data, head + 38)?,
            i16_at(data, head + 40)?,
            i16_at(data, head + 42)?,
        ];
        let ascent = i16_at(data, hhea + 4)?;
        let descent = i16_at(data, hhea + 6)?;
        let num_glyphs = u16_at(data, maxp + 4)? as usize;
        let num_hmetrics = (u16_at(data, hhea + 34)? as usize).max(1);

        let mut advances = vec![0u16; num_glyphs.max(1)];
        for gid in 0..num_glyphs {
            let index = gid.min(num_hmetrics - 1);
            advances[gid] = u16_at(data, hmtx + index * 4)?;
        }

        let cmap = parse_cmap(data)?;
        if cmap.is_empty() {
            return None;
        }

        Some(Self {
            data: data.to_vec(),
            name: name.to_string(),
            units_per_em,
            ascent,
            descent,
            bbox,
            cmap,
            advances,
        })
    }

    pub fn gid(&self, ch: char) -> u16 {
        let code = ch as u32;
        match self.cmap.binary_search_by_key(&code, |(value, _)| *value) {
            Ok(index) => self.cmap[index].1,
            Err(_) => 0,
        }
    }

    /// Advance width in 1/1000 em units (PDF text space).
    pub fn width(&self, gid: u16) -> u16 {
        let advance = self
            .advances
            .get(gid as usize)
            .copied()
            .unwrap_or(self.units_per_em / 2);
        ((advance as u32 * 1000) / self.units_per_em as u32) as u16
    }

    pub fn ascent_1000(&self) -> i16 {
        ((self.ascent as i32 * 1000) / self.units_per_em as i32) as i16
    }

    pub fn descent_1000(&self) -> i16 {
        ((self.descent as i32 * 1000) / self.units_per_em as i32) as i16
    }

    pub fn bbox_1000(&self) -> [i16; 4] {
        self.bbox
            .map(|value| ((value as i32 * 1000) / self.units_per_em as i32) as i16)
    }

    pub fn line_width(&self, text: &str, size: f32) -> f32 {
        let units: u32 = text.chars().map(|ch| self.width(self.gid(ch)) as u32).sum();
        units as f32 * size / 1000.0
    }

    /// Hex encoded glyph ids, ready for `<...> Tj`.
    pub fn encode(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() * 4);
        for ch in text.chars() {
            out.push_str(&format!("{:04X}", self.gid(ch)));
        }
        out
    }

    /// `/W` array for the glyphs actually used.
    pub fn widths_array(&self, gids: &[u16]) -> String {
        let mut sorted = gids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut out = String::from("[");
        let mut index = 0;
        while index < sorted.len() {
            let start = sorted[index];
            let mut end = index;
            while end + 1 < sorted.len() && sorted[end + 1] == sorted[end] + 1 {
                end += 1;
            }
            out.push_str(&format!("{start} ["));
            for gid in &sorted[index..=end] {
                out.push_str(&format!("{} ", self.width(*gid)));
            }
            out.push_str("] ");
            index = end + 1;
        }
        out.push(']');
        out
    }
}

fn parse_cmap(data: &[u8]) -> Option<Vec<(u32, u16)>> {
    let cmap = table(data, b"cmap")?;
    let count = u16_at(data, cmap + 2)? as usize;
    let mut best: Option<(usize, u8)> = None;
    for index in 0..count {
        let record = cmap + 4 + index * 8;
        let platform = u16_at(data, record)?;
        let encoding = u16_at(data, record + 2)?;
        let subtable = cmap + u32_at(data, record + 4)? as usize;
        let format = u16_at(data, subtable)?;
        let rank = match (platform, encoding, format) {
            (3, 10, 12) | (0, 4, 12) | (0, 6, 12) => 4,
            (3, 1, 4) => 3,
            (0, 3, 4) | (0, 4, 4) => 2,
            _ => 0,
        };
        if rank > 0 && best.map(|(_, current)| rank > current).unwrap_or(true) {
            best = Some((subtable, rank));
        }
    }

    let (subtable, _) = best?;
    let format = u16_at(data, subtable)?;
    let mut entries: Vec<(u32, u16)> = Vec::new();

    if format == 4 {
        let seg_count = (u16_at(data, subtable + 6)? / 2) as usize;
        let end_codes = subtable + 14;
        let start_codes = end_codes + seg_count * 2 + 2;
        let deltas = start_codes + seg_count * 2;
        let ranges = deltas + seg_count * 2;
        for segment in 0..seg_count {
            let end = u16_at(data, end_codes + segment * 2)?;
            let start = u16_at(data, start_codes + segment * 2)?;
            if start == 0xFFFF || start > end {
                continue;
            }
            let delta = u16_at(data, deltas + segment * 2)? as i32;
            let range_offset = u16_at(data, ranges + segment * 2)? as usize;
            for code in start..=end {
                let gid = if range_offset == 0 {
                    (code as i32 + delta) as u16
                } else {
                    let address = ranges + segment * 2 + range_offset + (code - start) as usize * 2;
                    match u16_at(data, address) {
                        Some(0) | None => 0,
                        Some(raw) => (raw as i32 + delta) as u16,
                    }
                };
                if gid != 0 {
                    entries.push((code as u32, gid));
                }
            }
        }
    } else if format == 12 {
        let groups = u32_at(data, subtable + 12)? as usize;
        for group in 0..groups {
            let base = subtable + 16 + group * 12;
            let start = u32_at(data, base)?;
            let end = u32_at(data, base + 4)?.min(0xFFFF);
            let start_gid = u32_at(data, base + 8)?;
            if start > 0xFFFF || start > end {
                continue;
            }
            for code in start..=end {
                let gid = (start_gid + (code - start)) as u16;
                if gid != 0 {
                    entries.push((code, gid));
                }
            }
        }
    }

    entries.sort_unstable_by_key(|(code, _)| *code);
    entries.dedup_by_key(|(code, _)| *code);
    Some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_font_parses_and_maps_turkish() {
        let Some(bytes) = crate::fonts::pdf_bytes() else {
            eprintln!("no system font available");
            return;
        };
        eprintln!(
            "font len {} head={} hhea={} maxp={} hmtx={} cmap={}",
            bytes.len(),
            table(bytes, b"head").is_some(),
            table(bytes, b"hhea").is_some(),
            table(bytes, b"maxp").is_some(),
            table(bytes, b"hmtx").is_some(),
            table(bytes, b"cmap").is_some(),
        );
        let parsed = PdfFont::load(bytes, "TestFont");
        let font = parsed.expect("system font should parse");
        for ch in ['ş', 'ğ', 'ı', 'İ', 'ç', 'ö', 'ü'] {
            assert_ne!(font.gid(ch), 0, "missing glyph for {ch}");
        }
        assert!(font.line_width("Türkçe", 11.0) > 0.0);
    }
}
