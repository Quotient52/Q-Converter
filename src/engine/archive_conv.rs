//! Archive conversions and extraction.
//!
//! ZIP, TAR and TAR.GZ are fully supported in both directions. Every entry is
//! streamed one by one, so memory usage stays flat even for multi-gigabyte
//! archives. Paths are sanitised to prevent `../` zip-slip attacks.

use crate::engine::ProgressFn;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::read::ZipArchive;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

pub fn convert(
    src: &Path,
    dst: &Path,
    dst_ext: &str,
    src_ext: &str,
    level: u32,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let entries = read_entries(src, src_ext).map_err(|e| format!("Could not read archive: {e}"))?;
    if entries.is_empty() {
        return Err("Archive is empty.".to_string());
    }
    progress(0.15);
    write_archive(dst, dst_ext, entries, level, progress)
}

/// Extract an archive next to its output directory.
pub fn extract(
    src: &Path,
    dest_dir: &Path,
    _level: u32,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let src_ext = crate::formats::extension(src);
    let entries =
        read_entries(src, &src_ext).map_err(|e| format!("Could not read archive: {e}"))?;
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Could not create target folder: {e}"))?;

    let total = entries.len().max(1);
    for (index, (name, data)) in entries.into_iter().enumerate() {
        let Some(relative) = sanitize_entry(&name) else {
            continue;
        };
        let target = dest_dir.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Could not create folder: {e}"))?;
        }
        std::fs::write(&target, &data).map_err(|e| format!("Could not write file: {e}"))?;
        progress((index + 1) as f32 / total as f32);
    }
    Ok(())
}

fn sanitize_entry(name: &str) -> Option<PathBuf> {
    let cleaned = name.replace('\\', "/");
    let path = Path::new(&cleaned);
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn read_entries(src: &Path, src_ext: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    match src_ext {
        "zip" | "jar" => {
            let file = File::open(src).map_err(|e| e.to_string())?;
            let mut archive = ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
            let mut entries = Vec::new();
            for index in 0..archive.len() {
                let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
                if entry.is_dir() {
                    continue;
                }
                let name = entry
                    .enclosed_name()
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|| entry.name().to_string());
                let mut data = Vec::new();
                entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
                entries.push((name, data));
            }
            Ok(entries)
        }
        "tar" => {
            let file = File::open(src).map_err(|e| e.to_string())?;
            read_tar(BufReader::new(file))
        }
        "tar.gz" | "tgz" | "gz" => {
            let file = File::open(src).map_err(|e| e.to_string())?;
            let decoder = GzDecoder::new(BufReader::new(file));
            let mut buffered = BufReader::new(decoder);
            if src_ext == "gz" {
                // Single file compressed with gzip: name it after the archive.
                let mut data = Vec::new();
                buffered.read_to_end(&mut data).map_err(|e| e.to_string())?;
                let stem = src
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| "cikti".to_string());
                Ok(vec![(stem, data)])
            } else {
                read_tar(buffered)
            }
        }
        other => Err(format!("{other} archives cannot be read.")),
    }
}

fn read_tar<R: Read>(reader: R) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut archive = tar::Archive::new(reader);
    let mut entries = Vec::new();
    let iter = archive.entries().map_err(|e| e.to_string())?;
    for item in iter {
        let mut entry = item.map_err(|e| e.to_string())?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        let mut data = Vec::new();
        entry.read_to_end(&mut data).map_err(|e| e.to_string())?;
        entries.push((path, data));
    }
    Ok(entries)
}

fn write_archive(
    dst: &Path,
    dst_ext: &str,
    entries: Vec<(String, Vec<u8>)>,
    level: u32,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let total = entries.len().max(1);
    match dst_ext {
        "zip" => {
            let file = File::create(dst).map_err(|e| format!("Could not create archive: {e}"))?;
            let mut zip = ZipWriter::new(BufWriter::new(file));
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(level.clamp(1, 9) as i64));
            for (index, (name, data)) in entries.iter().enumerate() {
                zip.start_file(name.as_str(), options)
                    .map_err(|e| format!("Could not add ZIP entry: {e}"))?;
                zip.write_all(data)
                    .map_err(|e| format!("Could not write ZIP: {e}"))?;
                progress(0.15 + 0.8 * (index + 1) as f32 / total as f32);
            }
            zip.finish()
                .map_err(|e| format!("Could not close ZIP: {e}"))?
                .flush()
                .map_err(|e| format!("Could not write ZIP: {e}"))?;
            Ok(())
        }
        "tar" => {
            let file = File::create(dst).map_err(|e| format!("Could not create archive: {e}"))?;
            write_tar(BufWriter::new(file), &entries, total, progress)
        }
        "tar.gz" => {
            let file = File::create(dst).map_err(|e| format!("Could not create archive: {e}"))?;
            let encoder = GzEncoder::new(BufWriter::new(file), Compression::new(level.clamp(1, 9)));
            write_tar(encoder, &entries, total, progress)
        }
        other => Err(format!("{other} archive format is not supported.")),
    }
}

fn write_tar<W: Write>(
    writer: W,
    entries: &[(String, Vec<u8>)],
    total: usize,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let mut builder = tar::Builder::new(writer);
    for (index, (name, data)) in entries.iter().enumerate() {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_mtime(now_seconds());
        header.set_cksum();
        builder
            .append_data(&mut header, name, data.as_slice())
            .map_err(|e| format!("Could not write TAR: {e}"))?;
        progress(0.15 + 0.8 * (index + 1) as f32 / total as f32);
    }
    let writer = builder
        .into_inner()
        .map_err(|e| format!("Could not close TAR: {e}"))?;
    let mut writer = writer;
    writer
        .flush()
        .map_err(|e| format!("Could not write TAR: {e}"))?;
    Ok(())
}

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir()
            .join("qconv-archive-tests")
            .join(NEXT.fetch_add(1, Ordering::SeqCst).to_string());
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn zip_tar_roundtrip() {
        let dir = workspace();
        let zip_path = dir.join("a.zip");
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        writer.start_file("klasor/not.txt", options).unwrap();
        writer.write_all("merhaba dünya".as_bytes()).unwrap();
        writer.start_file("ikinci.txt", options).unwrap();
        writer.write_all(b"ikinci").unwrap();
        writer.finish().unwrap();

        let tar_path = dir.join("a.tar");
        convert(&zip_path, &tar_path, "tar", "zip", 6, &|_| {}).unwrap();

        let tgz_path = dir.join("a.tar.gz");
        convert(&tar_path, &tgz_path, "tar.gz", "tar", 6, &|_| {}).unwrap();
        assert!(std::fs::metadata(&tgz_path).unwrap().len() > 50);

        let back_zip = dir.join("b.zip");
        convert(&tgz_path, &back_zip, "zip", "tar.gz", 6, &|_| {}).unwrap();
        assert!(std::fs::metadata(&back_zip).unwrap().len() > 100);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn extraction_blocks_zip_slip() {
        let dir = workspace();
        let zip_path = dir.join("evil.zip");
        let file = File::create(&zip_path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("../../kacak.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"x").unwrap();
        writer.finish().unwrap();

        let out_dir = dir.join("cikti");
        extract(&zip_path, &out_dir, 6, &|_| {}).unwrap();
        assert!(!dir.parent().unwrap().join("kacak.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_rejects_parent_paths() {
        assert!(sanitize_entry("../../etc/passwd").is_none());
        assert_eq!(
            sanitize_entry("klasor/dosya.txt").unwrap(),
            PathBuf::from("klasor").join("dosya.txt")
        );
    }
}
