//! Persistent user settings.
//!
//! Stored as human editable JSON inside the per-user config directory:
//!   Windows: %APPDATA%\Q-Converter\settings.json
//!   Linux:   $XDG_CONFIG_HOME/q-converter/settings.json
//!   macOS:   ~/Library/Application Support/Q-Converter/settings.json

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub dark_mode: bool,
    /// Accent colour key: blue | violet | emerald | rose | amber
    pub accent: String,
    /// Number of worker threads used for batch conversions.
    pub worker_threads: usize,
    /// Default output directory. `None` = next to the source file.
    pub output_dir: Option<String>,
    /// Optional explicit path to `ffmpeg.exe`.
    pub ffmpeg_path: Option<String>,
    /// JPEG / WEBP quality (1-100).
    pub image_quality: u8,
    /// Downscale longest edge to this many pixels (0 = keep original).
    pub max_image_size: u32,
    /// Audio bitrate in kbps.
    pub audio_bitrate: u32,
    /// x264 CRF value (lower = better quality).
    pub video_crf: u32,
    /// Deflate level used for archives (1-9).
    pub archive_level: u32,
    /// Overwrite existing files instead of creating `name (1).ext`.
    pub overwrite: bool,
    /// Check GitHub releases on startup.
    pub check_updates: bool,
    /// UI mode: `simple` (only target format) or `advanced` (all options).
    pub mode: String,
    /// Last selected category key.
    pub last_category: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark_mode: true,
            accent: "blue".to_string(),
            worker_threads: default_workers(),
            output_dir: None,
            ffmpeg_path: None,
            image_quality: 92,
            max_image_size: 0,
            audio_bitrate: 192,
            video_crf: 23,
            archive_level: 6,
            overwrite: false,
            check_updates: true,
            mode: "simple".to_string(),
            last_category: "image".to_string(),
        }
    }
}

pub fn default_workers() -> usize {
    let logical = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    logical.clamp(1, 8)
}

impl Settings {
    pub fn config_dir() -> Option<PathBuf> {
        #[cfg(target_os = "windows")]
        {
            if let Ok(appdata) = std::env::var("APPDATA") {
                return Some(PathBuf::from(appdata).join("Q-Converter"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(home) = std::env::var("HOME") {
                return Some(
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                        .join("Q-Converter"),
                );
            }
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
                return Some(PathBuf::from(xdg).join("q-converter"));
            }
            if let Ok(home) = std::env::var("HOME") {
                return Some(PathBuf::from(home).join(".config").join("q-converter"));
            }
        }
        None
    }

    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("settings.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str::<Settings>(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let Some(path) = Self::config_path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, raw).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_sane() {
        let s = Settings::default();
        assert!(s.worker_threads >= 1 && s.worker_threads <= 8);
        assert!(s.image_quality >= 1 && s.image_quality <= 100);
    }

    #[test]
    fn json_roundtrip() {
        let s = Settings::default();
        let raw = serde_json::to_string(&s).unwrap();
        let back: Settings = serde_json::from_str(&raw).unwrap();
        assert_eq!(back.dark_mode, s.dark_mode);
        assert_eq!(back.audio_bitrate, s.audio_bitrate);
    }
}
