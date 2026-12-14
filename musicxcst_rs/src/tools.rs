//! Locating and installing the external tools: yt-dlp, FFmpeg/ffprobe, a JavaScript runtime.

use crate::settings::app_data_dir;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

pub const FFMPEG_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
pub const YTDLP_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe";
pub const YTDLP_RELEASE_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";

/// A command that never flashes a console window and always talks UTF-8.
pub fn cmd(program: impl AsRef<OsStr>) -> Command {
    let mut c = Command::new(program);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    c
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for candidate in [format!("{name}.exe"), name.to_string()] {
            let full = dir.join(&candidate);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

pub fn managed_ffmpeg_dir() -> PathBuf {
    app_data_dir().join("ffmpeg")
}

pub fn managed_ytdlp_path() -> PathBuf {
    app_data_dir().join("bin").join("yt-dlp.exe")
}

fn first_line_of(output: &std::process::Output) -> String {
    let text = if output.stdout.is_empty() { &output.stderr } else { &output.stdout };
    String::from_utf8_lossy(text).lines().next().unwrap_or("").trim().to_string()
}

pub fn binary_version(binary: &Path, flag: &str) -> String {
    match cmd(binary).arg(flag).output() {
        Ok(out) => {
            let line = first_line_of(&out);
            if line.is_empty() { "Unknown version".into() } else { line }
        }
        Err(e) => format!("Error: {e}"),
    }
}

#[derive(Clone, Debug, Default)]
pub struct FfmpegStatus {
    pub ffmpeg: Option<PathBuf>,
    pub ffprobe: Option<PathBuf>,
    pub ffmpeg_version: String,
    pub ffprobe_version: String,
    pub ready: bool,
}

fn resolve_ffmpeg_binary(name: &str, mode: &str, custom: &str) -> Option<PathBuf> {
    let exe = format!("{name}.exe");
    match mode {
        "managed" => {
            let p = managed_ffmpeg_dir().join("bin").join(&exe);
            p.exists().then_some(p)
        }
        "custom" if !custom.trim().is_empty() => {
            let c = PathBuf::from(custom.trim());
            let p = if c.is_dir() {
                c.join(&exe)
            } else if c.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("ffmpeg.exe")).unwrap_or(false) {
                c.with_file_name(&exe)
            } else {
                c
            };
            p.exists().then_some(p)
        }
        _ => which(name),
    }
}

pub fn probe_ffmpeg(mode: &str, custom: &str) -> FfmpegStatus {
    let ffmpeg = resolve_ffmpeg_binary("ffmpeg", mode, custom);
    let ffprobe = resolve_ffmpeg_binary("ffprobe", mode, custom);
    let version = |p: &Option<PathBuf>| p.as_ref().map(|p| binary_version(p, "-version")).unwrap_or_else(|| "Not found".into());
    FfmpegStatus {
        ffmpeg_version: version(&ffmpeg),
        ffprobe_version: version(&ffprobe),
        ready: ffmpeg.is_some() && ffprobe.is_some(),
        ffmpeg,
        ffprobe,
    }
}

/// The app-managed yt-dlp wins over one on PATH because the app can keep it current.
pub fn ytdlp_binary() -> Option<PathBuf> {
    let managed = managed_ytdlp_path();
    if managed.is_file() { Some(managed) } else { which("yt-dlp") }
}

pub fn ytdlp_version(binary: &Path) -> String {
    match cmd(binary).arg("--version").output() {
        Ok(out) if out.status.success() => first_line_of(&out),
        _ => String::new(),
    }
}

fn parse_version(text: &str) -> Option<(u32, u32)> {
    let digits: String = text.chars().skip_while(|c| !c.is_ascii_digit()).collect();
    let mut parts = digits.split(|c: char| !c.is_ascii_digit());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor))
}

/// Deno 2.3+ or Node 22+, which yt-dlp needs for YouTube's challenge solver.
pub fn js_runtime() -> Option<(String, PathBuf)> {
    for (name, minimum) in [("deno", (2, 3)), ("node", (22, 0))] {
        let Some(exe) = which(name) else { continue };
        let Ok(out) = cmd(&exe).arg("--version").output() else { continue };
        if !out.status.success() {
            continue;
        }
        if let Some(v) = parse_version(&first_line_of(&out)) {
            if v >= minimum {
                return Some((name.to_string(), exe));
            }
        }
    }
    None
}

#[derive(Clone, Debug, Default)]
pub struct ToolsStatus {
    pub ytdlp: Option<PathBuf>,
    pub ytdlp_version: String,
    pub ffmpeg: FfmpegStatus,
    pub js: Option<String>,
}

pub fn probe_all(ffmpeg_mode: &str, custom: &str) -> ToolsStatus {
    let ytdlp = ytdlp_binary();
    let version = ytdlp.as_ref().map(|p| ytdlp_version(p)).unwrap_or_default();
    ToolsStatus {
        ytdlp,
        ytdlp_version: version,
        ffmpeg: probe_ffmpeg(ffmpeg_mode, custom),
        js: js_runtime().map(|(name, _)| name),
    }
}

pub fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("MusicXCST-Downloader")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

/// After an update from the Python edition, the old `_internal` runtime folder sits next to the exe.
/// The Rust app does not use it, so remove it. Only runs from the installed exe, never a dev build.
pub fn remove_python_leftovers() {
    let Ok(exe) = std::env::current_exe() else { return };
    let installed = exe.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case("MusicXCST Downloader.exe")).unwrap_or(false);
    let Some(dir) = exe.parent() else { return };
    let stale = dir.join("_internal");
    if installed && stale.is_dir() {
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(stale);
        });
    }
}

pub fn human_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1_073_741_824.0 {
        format!("{:.2} GB", b / 1_073_741_824.0)
    } else if b >= 1_048_576.0 {
        format!("{:.1} MB", b / 1_048_576.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Streams `url` to `dest` through a `.part` file. `progress` gets (0..=1, status text).
pub fn download_to(url: &str, dest: &Path, progress: &mut dyn FnMut(f32, String)) -> Result<(), String> {
    let client = http_client()?;
    let mut response = client.get(url).send().map_err(|e| format!("Could not reach the server: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download failed (HTTP {}).", response.status().as_u16()));
    }
    let total = response.content_length().unwrap_or(0);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    let mut last = std::time::Instant::now();
    loop {
        let n = response.read(&mut buf).map_err(|e| format!("Connection lost: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        if last.elapsed().as_millis() > 60 {
            last = std::time::Instant::now();
            let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
            let text = if total > 0 {
                format!("{} / {}", human_bytes(done), human_bytes(total))
            } else {
                human_bytes(done)
            };
            progress(frac, text);
        }
    }
    drop(file);
    std::fs::rename(&part, dest).map_err(|e| format!("Could not finish the file: {e}"))?;
    progress(1.0, "Download complete".into());
    Ok(())
}

pub fn install_ytdlp(progress: &mut dyn FnMut(f32, String)) -> Result<String, String> {
    let dest = managed_ytdlp_path();
    download_to(YTDLP_URL, &dest, progress)?;
    let version = ytdlp_version(&dest);
    if version.is_empty() {
        return Err("yt-dlp was downloaded but did not start. Antivirus may have blocked it.".into());
    }
    Ok(version)
}

pub fn install_ffmpeg(progress: &mut dyn FnMut(f32, String)) -> Result<(), String> {
    let zip_path = std::env::temp_dir().join(format!("musicxcst-ffmpeg-{}.zip", std::process::id()));
    let result = (|| {
        download_to(FFMPEG_URL, &zip_path, &mut |f, s| progress(f * 0.9, s))?;
        progress(0.92, "Unpacking FFmpeg...".into());
        extract_ffmpeg(&zip_path, &managed_ffmpeg_dir())?;
        progress(1.0, "FFmpeg ready".into());
        Ok(())
    })();
    let _ = std::fs::remove_file(&zip_path);
    result
}

pub fn extract_ffmpeg(zip_path: &Path, target: &Path) -> Result<(), String> {
    let staging = target.with_extension("staging");
    let _ = std::fs::remove_dir_all(&staging);
    let bin = staging.join("bin");
    std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    let file = std::fs::File::open(zip_path).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("The FFmpeg archive is damaged: {e}"))?;
    let mut found = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = Path::new(&entry.name().replace('\\', "/"))
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name != "ffmpeg.exe" && name != "ffprobe.exe" {
            continue;
        }
        let mut out = std::fs::File::create(bin.join(&name)).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        found.push(name);
    }
    if found.len() < 2 {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("The FFmpeg download did not contain ffmpeg.exe and ffprobe.exe.".into());
    }
    let _ = std::fs::remove_dir_all(target);
    std::fs::rename(&staging, target).map_err(|e| format!("Could not install FFmpeg: {e}"))
}

/// Newest yt-dlp release tag, e.g. "2026.12.01".
pub fn latest_ytdlp_version() -> Result<String, String> {
    let client = http_client()?;
    let value: serde_json::Value = client
        .get(YTDLP_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    value["tag_name"].as_str().map(|s| s.trim_start_matches('v').to_string()).ok_or_else(|| "No release tag found.".to_string())
}

/// Open a folder, or reveal a file inside its folder.
pub fn reveal(path: &str) {
    let p = Path::new(path);
    let mut c = Command::new("explorer.exe");
    if p.is_file() {
        c.arg(format!("/select,{}", p.display()));
    } else if p.is_dir() {
        c.arg(p);
    } else if let Some(parent) = p.parent().filter(|d| d.is_dir()) {
        c.arg(parent);
    } else {
        return;
    }
    let _ = c.spawn();
}

pub fn open_url(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        let _ = Command::new("explorer.exe").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse() {
        assert_eq!(parse_version("deno 2.3.1 (stable)"), Some((2, 3)));
        assert_eq!(parse_version("v22.11.0"), Some((22, 11)));
        assert_eq!(parse_version("nothing"), None);
    }

    #[test]
    fn bytes_are_readable() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1_048_576), "1.0 MB");
    }
}
