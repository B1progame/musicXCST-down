//! Looks for a newer MusicXCST release on GitHub. It only tells the user; it never installs anything.

use crate::tools;

pub const REPOSITORY: &str = "B1progame/musicXCST-down";

#[derive(Clone, Debug, Default)]
pub struct UpdateInfo {
    pub version: String,
    pub available: bool,
    pub release_url: String,
    pub installer_url: String,
    pub installer_api_url: String,
    pub installer_digest: String,
}

fn version_tuple(v: &str) -> Vec<u32> {
    v.trim_start_matches(['v', 'V'])
        .split('.')
        .map(|p| p.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let (mut a, mut b) = (version_tuple(latest), version_tuple(current));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

fn github_token() -> Option<String> {
    let gh = tools::which("gh")?;
    let out = tools::cmd(gh).args(["auth", "token"]).output().ok()?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !token.is_empty()).then_some(token)
}

pub fn check(current: &str) -> Result<UpdateInfo, String> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let client = tools::http_client()?;
    let fetch = |token: Option<&str>| {
        let mut req = client.get(&url).header("Accept", "application/vnd.github+json").timeout(std::time::Duration::from_secs(20));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        req.send()
    };
    let mut response = fetch(None).map_err(|e| format!("GitHub could not be reached: {e}"))?;
    if matches!(response.status().as_u16(), 401 | 403 | 404) {
        // The repository is private, so retry with the GitHub CLI's login if there is one.
        let token = github_token().ok_or("No release is visible. Sign in with the GitHub CLI (gh auth login) to check a private repository.")?;
        response = fetch(Some(&token)).map_err(|e| format!("GitHub could not be reached: {e}"))?;
    }
    if !response.status().is_success() {
        return Err(format!("GitHub answered with HTTP {}.", response.status().as_u16()));
    }
    let value: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    let tag = value["tag_name"].as_str().unwrap_or("").trim_start_matches(['v', 'V']).to_string();
    if tag.is_empty() {
        return Err("The latest release has no version tag.".into());
    }
    let assets = value["assets"].as_array().cloned().unwrap_or_default();
    let is_exe = |a: &serde_json::Value| a["name"].as_str().map(|n| n.to_lowercase().ends_with(".exe")).unwrap_or(false);
    let installer = assets
        .iter()
        .find(|a| is_exe(a) && a["name"].as_str().map(|n| n.to_lowercase().contains("setup")).unwrap_or(false))
        .or_else(|| assets.iter().find(|a| is_exe(a)));
    let tag_name = value["tag_name"].as_str().unwrap_or("");
    let name = installer.and_then(|a| a["name"].as_str()).unwrap_or("");
    let installer_url = if !tag_name.is_empty() && !name.is_empty() {
        format!("https://github.com/{REPOSITORY}/releases/download/{tag_name}/{name}")
    } else {
        String::new()
    };
    Ok(UpdateInfo {
        installer_url,
        installer_api_url: installer.and_then(|a| a["url"].as_str()).unwrap_or("").to_string(),
        installer_digest: installer.and_then(|a| a["digest"].as_str()).unwrap_or("").to_string(),
        available: is_newer(&tag, current),
        release_url: value["html_url"].as_str().unwrap_or("").to_string(),
        version: tag,
    })
}

/// Downloads the release installer, checks its SHA-256 when GitHub published one, and starts it.
/// The caller should exit right after so the installer can replace the running files.
pub fn download_and_launch(info: &UpdateInfo, progress: &mut dyn FnMut(f32, String)) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    if info.installer_url.is_empty() {
        return Err(format!("GitHub release {} has no Windows installer asset.", info.version));
    }
    if !info.installer_url.starts_with("https://github.com/") {
        return Err("The update installer must be hosted on GitHub.".into());
    }
    let client = tools::http_client()?;
    let mut response = client.get(&info.installer_url).send().map_err(|e| e.to_string())?;
    if response.status().as_u16() == 404 || response.status().as_u16() == 403 {
        // Private repository: use the API asset URL with the GitHub CLI's token.
        let token = github_token().ok_or("The release asset is not public. Sign in with the GitHub CLI (gh auth login).")?;
        if !info.installer_api_url.starts_with("https://api.github.com/") {
            return Err("GitHub could not provide the installer (HTTP 404).".into());
        }
        response = client
            .get(&info.installer_api_url)
            .header("Accept", "application/octet-stream")
            .bearer_auth(token)
            .send()
            .map_err(|e| e.to_string())?;
    }
    if !response.status().is_success() {
        return Err(format!("GitHub could not provide the installer (HTTP {}).", response.status().as_u16()));
    }
    let total = response.content_length().unwrap_or(0);
    let target = std::env::temp_dir().join("MusicXCST-Downloader-update.exe");
    let mut file = std::fs::File::create(&target).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 512 * 1024];
    let mut done = 0u64;
    loop {
        let n = response.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hasher.update(&buf[..n]);
        done += n as u64;
        if total > 0 {
            progress(done as f32 / total as f32, format!("{} / {}", tools::human_bytes(done), tools::human_bytes(total)));
        }
    }
    drop(file);
    let expected = info.installer_digest.trim_start_matches("sha256:").trim().to_lowercase();
    if !expected.is_empty() {
        let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if actual != expected {
            let _ = std::fs::remove_file(&target);
            return Err("The downloaded installer failed its SHA-256 integrity check.".into());
        }
    }
    std::process::Command::new(&target).args(["--wait-pid", &std::process::id().to_string()]).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_compare() {
        assert!(is_newer("6.0.1", "6.0.0"));
        assert!(is_newer("v6.1", "6.0.9"));
        assert!(!is_newer("6.0.0", "6.0.0"));
        assert!(!is_newer("5.9.9", "6.0.0"));
    }
}
