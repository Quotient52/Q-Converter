//! Audio / video conversions driven by an external FFmpeg binary.
//!
//! FFmpeg is the only sane way to get hardware accelerated, format-complete
//! A/V support without bloating the executable with codec libraries. The app
//! auto-detects `ffmpeg` on the PATH (or next to the executable) and can be
//! pointed at a custom binary in the settings.
//!
//! Progress is parsed from `-progress pipe:1` so the user sees real percentage.

use crate::engine::{ConvertOptions, ProgressFn};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Locate an FFmpeg executable, honouring the user setting first.
pub fn find_ffmpeg(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
    }
    for candidate in ["ffmpeg", "ffmpeg.exe"] {
        if let Ok(output) = Command::new(candidate)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .output()
        {
            if output.status.success() {
                return Some(PathBuf::from(candidate));
            }
        }
    }
    // Portable layout: `ffmpeg/bin/ffmpeg.exe` beside the app.
    let mut bases: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            bases.push(dir.to_path_buf());
            if let Some(parent) = dir.parent() {
                bases.push(parent.to_path_buf());
            }
        }
    }
    for base in bases {
        for relative in [
            "ffmpeg.exe",
            "ffmpeg/bin/ffmpeg.exe",
            "ffmpeg/ffmpeg.exe",
            "bin/ffmpeg.exe",
        ] {
            let candidate = base.join(relative);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn convert(
    src: &Path,
    dst: &Path,
    dst_ext: &str,
    options: &ConvertOptions,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let ffmpeg = find_ffmpeg(options.ffmpeg_path.as_deref()).ok_or_else(|| {
        "FFmpeg bulunamadı. Ayarlar bölümünden FFmpeg yolunu seçin veya ffmpeg'i PATH'e ekleyin."
            .to_string()
    })?;

    let total_seconds = probe_duration(&ffmpeg, src).unwrap_or(0.0);
    let bitrate = format!("{}k", options.audio_bitrate);
    let crf = options.video_crf.to_string();

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-y".into(),
        "-i".into(),
        src.to_string_lossy().to_string(),
    ];

    match dst_ext {
        "mp3" => {
            args.extend(["-vn", "-c:a", "libmp3lame", "-b:a", bitrate.as_str()].map(String::from))
        }
        "wav" => args.extend(["-vn", "-c:a", "pcm_s16le"].map(String::from)),
        "flac" => args.extend(["-vn", "-c:a", "flac"].map(String::from)),
        "aac" | "m4a" => {
            args.extend(["-vn", "-c:a", "aac", "-b:a", bitrate.as_str()].map(String::from))
        }
        "ogg" => args.extend(["-vn", "-c:a", "libvorbis", "-q:a", "5"].map(String::from)),
        "opus" => {
            args.extend(["-vn", "-c:a", "libopus", "-b:a", bitrate.as_str()].map(String::from))
        }
        "gif" => {
            let graph = "[0:v] fps=12,scale=480:-1:flags=lanczos,split [a][b];\
                         [a] palettegen [p];[b][p] paletteuse";
            args.extend(["-filter_complex", graph, "-loop", "0"].map(String::from));
        }
        "png" | "jpg" => {
            args.extend(["-frames:v", "1"].map(String::from));
            if dst_ext == "png" {
                args.extend(["-update", "1"].map(String::from));
            } else {
                args.extend(["-q:v", "2", "-update", "1"].map(String::from));
            }
        }
        "webm" => args.extend(
            [
                "-c:v",
                "libvpx-vp9",
                "-crf",
                crf.as_str(),
                "-b:v",
                "0",
                "-c:a",
                "libopus",
                "-b:a",
                bitrate.as_str(),
            ]
            .map(String::from),
        ),
        "avi" => args.extend(
            [
                "-c:v",
                "mpeg4",
                "-q:v",
                "4",
                "-c:a",
                "libmp3lame",
                "-b:a",
                bitrate.as_str(),
            ]
            .map(String::from),
        ),
        "mp4" | "mkv" | "mov" => args.extend(
            [
                "-c:v",
                "libx264",
                "-preset",
                "medium",
                "-crf",
                crf.as_str(),
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                bitrate.as_str(),
                "-movflags",
                "+faststart",
            ]
            .map(String::from),
        ),
        other => {
            return Err(format!(
                "{} biçimine ses/video dönüşümü desteklenmiyor.",
                crate::formats::label(other)
            ))
        }
    }

    args.extend(["-progress", "pipe:1", "-nostats"].map(String::from));
    args.push(dst.to_string_lossy().to_string());

    run_ffmpeg(&ffmpeg, &args, total_seconds, progress)
}

fn run_ffmpeg(
    ffmpeg: &Path,
    args: &[String],
    total_seconds: f64,
    progress: ProgressFn<'_>,
) -> Result<(), String> {
    let mut child = Command::new(ffmpeg)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("FFmpeg başlatılamadı: {e}"))?;

    let stderr_handle = child.stderr.take().map(|stderr| {
        std::thread::spawn(move || {
            let mut buffer = String::new();
            let mut reader = BufReader::new(stderr);
            let _ = reader.read_to_string(&mut buffer);
            buffer
        })
    });

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            if let Some(value) = line.strip_prefix("out_time_us=") {
                if total_seconds > 0.0 {
                    if let Ok(micros) = value.trim().parse::<f64>() {
                        let ratio = (micros / 1_000_000.0 / total_seconds).clamp(0.0, 0.99);
                        progress(ratio as f32);
                    }
                }
            } else if line.starts_with("progress=end") {
                progress(0.99);
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("FFmpeg beklenirken hata: {e}"))?;
    let stderr_text = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let tail: Vec<&str> = stderr_text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(format!(
            "FFmpeg dönüşümü başarısız oldu.\n{}",
            tail.join("\n")
        ));
    }
    Ok(())
}

fn probe_duration(ffmpeg: &Path, src: &Path) -> Option<f64> {
    let probe_name = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    let sibling = ffmpeg.with_file_name(probe_name);
    let probe: PathBuf = if sibling.is_file() {
        sibling
    } else {
        PathBuf::from("ffprobe")
    };

    let output = Command::new(probe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
        ])
        .arg(src)
        .stdin(Stdio::null())
        .output()
        .ok()?;

    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<f64>()
        .ok()
}

/// First line of `ffmpeg -version`, used in the settings dialog.
pub fn version(ffmpeg: &Path) -> Option<String> {
    let output = Command::new(ffmpeg)
        .arg("-version")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines().next().map(|line| line.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ConvertOptions;

    #[test]
    fn detects_ffmpeg_or_skips() {
        if let Some(path) = find_ffmpeg(None) {
            assert!(path.to_string_lossy().to_lowercase().contains("ffmpeg"));
        }
    }

    #[test]
    fn wav_to_mp3_smoke_test() {
        let Some(ffmpeg) = find_ffmpeg(None) else {
            return; // no ffmpeg installed, nothing to test
        };
        let dir = std::env::temp_dir().join("qconv-media-tests");
        let _ = std::fs::create_dir_all(&dir);
        let wav = dir.join("tone.wav");
        let generated = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
            ])
            .arg(&wav)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if generated.map(|s| !s.success()).unwrap_or(true) {
            return;
        }

        let mp3 = dir.join("tone.mp3");
        convert(&wav, &mp3, "mp3", &ConvertOptions::default(), &|_| {}).unwrap();
        assert!(std::fs::metadata(&mp3).unwrap().len() > 1000);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
