//! GitHub Releases based auto-update.
//!
//! The updater asks the GitHub REST API for the latest release of the
//! repository, compares the tag with the compiled-in version and (if newer)
//! downloads the `Setup.exe` asset and launches the Inno Setup installer in
//! silent mode.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub tag: String,
    pub version: String,
    pub notes: String,
    pub page_url: String,
    pub installer_url: Option<String>,
    pub published_at: String,
}

#[derive(Clone, Debug, Default)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading(f32),
    Ready(PathBuf),
    Failed(String),
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Query `https://api.github.com/repos/<repo>/releases/latest`.
pub fn check_latest(repo: &str) -> Result<Option<ReleaseInfo>, String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(20))
        .build();

    let response = match agent
        .get(&url)
        .set("User-Agent", &format!("Q-Converter/{}", current_version()))
        .set("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(ureq::Error::Status(code, _)) => return Err(format!("GitHub API returned {code}.")),
        Err(err) => return Err(format!("Could not reach the update server: {err}")),
    };

    let json: serde_json::Value = response
        .into_json()
        .map_err(|e| format!("Could not read release info: {e}"))?;

    let tag = json["tag_name"].as_str().unwrap_or_default().to_string();
    if tag.is_empty() {
        return Ok(None);
    }

    let installer_url = json["assets"].as_array().and_then(|assets| {
        assets
            .iter()
            .filter_map(|asset| asset["browser_download_url"].as_str())
            .find(|url| url.to_lowercase().ends_with("setup.exe"))
            .map(str::to_string)
    });

    Ok(Some(ReleaseInfo {
        version: tag.trim_start_matches('v').to_string(),
        tag,
        notes: json["body"].as_str().unwrap_or_default().to_string(),
        page_url: json["html_url"].as_str().unwrap_or_default().to_string(),
        published_at: json["published_at"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        installer_url,
    }))
}

/// Semantic-ish version comparison: `1.4.2` > `1.4.1`, `v2.0` > `1.99.99`.
pub fn is_newer(remote: &str, current: &str) -> bool {
    fn parse(text: &str) -> Vec<u64> {
        text.trim()
            .trim_start_matches(['v', 'V'])
            .split(|c: char| c == '.' || c == '-' || c == '+' || c == '_')
            .map(|part| {
                part.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    }
    let remote_parts = parse(remote);
    let current_parts = parse(current);
    let len = remote_parts.len().max(current_parts.len());
    for index in 0..len {
        let r = remote_parts.get(index).copied().unwrap_or(0);
        let c = current_parts.get(index).copied().unwrap_or(0);
        if r != c {
            return r > c;
        }
    }
    false
}

/// Download the installer into the temp directory, reporting progress.
pub fn download_installer(
    url: &str,
    tag: &str,
    progress: &(dyn Fn(f32) + Sync),
) -> Result<PathBuf, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(15))
        .build();
    let response = agent
        .get(url)
        .set("User-Agent", &format!("Q-Converter/{}", current_version()))
        .call()
        .map_err(|e| format!("Could not start download: {e}"))?;

    let total: u64 = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);

    let file_name = url
        .rsplit('/')
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("Q-Converter-Setup.exe");
    let safe_tag = tag.replace(
        |c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-',
        "_",
    );
    let destination = std::env::temp_dir().join(format!("Q-Converter-{safe_tag}-{file_name}"));

    let mut reader = response.into_reader();
    let mut file = std::fs::File::create(&destination)
        .map_err(|e| format!("Could not create temp file: {e}"))?;
    let mut buffer = [0u8; 64 * 1024];
    let mut written: u64 = 0;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|e| format!("Download error: {e}"))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])
            .map_err(|e| format!("Could not write to file: {e}"))?;
        written += read as u64;
        if total > 0 {
            progress((written as f32 / total as f32).clamp(0.0, 1.0));
        }
    }
    file.flush()
        .map_err(|e| format!("Could not close file: {e}"))?;
    progress(1.0);
    Ok(destination)
}

/// Start the installer silently; the caller should then exit the application.
pub fn launch_installer(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new(path)
            .args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/CLOSEAPPLICATIONS",
                "/RESTARTAPPLICATIONS",
            ])
            .spawn()
            .map_err(|e| format!("Could not start installer: {e}"))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new(path)
            .spawn()
            .map_err(|e| format!("Could not start installer: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison() {
        assert!(is_newer("v1.2.0", "1.1.9"));
        assert!(is_newer("2.0", "1.99.99"));
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("v0.9.9", "1.0.0"));
        assert!(is_newer("1.0.1", "1.0"));
    }

    #[test]
    fn installer_asset_is_detected() {
        let raw = r#"{
            "tag_name": "v1.4.0",
            "body": "Yeni özellikler",
            "html_url": "https://github.com/Quotient52/Q-Converter/releases/tag/v1.4.0",
            "published_at": "2026-01-01T10:00:00Z",
            "assets": [
                {"browser_download_url": "https://github.com/x/Q-Converter-Setup.exe"},
                {"browser_download_url": "https://github.com/x/source.zip"}
            ]
        }"#;
        let json: serde_json::Value = serde_json::from_str(raw).unwrap();
        let setup = json["assets"].as_array().and_then(|assets| {
            assets
                .iter()
                .filter_map(|a| a["browser_download_url"].as_str())
                .find(|u| u.to_lowercase().ends_with("setup.exe"))
        });
        assert_eq!(setup, Some("https://github.com/x/Q-Converter-Setup.exe"));
    }
}
