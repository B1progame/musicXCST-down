//! The download engine: analysis and downloads through the yt-dlp executable, with the same
//! cookie fallbacks as the Python app (cookie file first, then installed browsers).

use crate::settings::{AUDIO_FORMATS, VIDEO_FORMATS, VIDEO_QUALITIES};
use crate::tools;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

// ------------------------------------------------------------------ small helpers

pub fn validate_url(url: &str) -> bool {
    let u = url.trim();
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"));
    match rest {
        Some(r) => !r.is_empty() && !r.starts_with('/') && !u.chars().any(char::is_whitespace),
        None => false,
    }
}

pub fn sanitize_filename(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { '_' } else { c })
        .collect();
    let trimmed = replaced.trim_matches(|c: char| c == ' ' || c == '.' || c == '_');
    let collapsed = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = collapsed.chars().take(180).collect();
    let cut = cut.trim().to_string();
    if cut.is_empty() { "download".into() } else { cut }
}

pub fn format_duration(seconds: f64) -> String {
    if seconds <= 0.0 {
        return "Unknown".into();
    }
    let s = seconds as u64;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{sec:02}") } else { format!("{m}:{sec:02}") }
}

pub fn format_size(bytes: f64) -> String {
    if bytes <= 0.0 {
        return String::new();
    }
    tools::human_bytes(bytes as u64)
}

fn is_real(v: &Value) -> bool {
    matches!(v.as_str(), Some(s) if s != "none" && !s.is_empty())
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

fn supports_atmos(f: &Value) -> bool {
    let mut haystack = String::new();
    for key in ["acodec", "format", "format_id", "format_note", "format_name", "audio_ext", "dynamic_range", "language"] {
        haystack.push_str(&text(f, key).to_lowercase());
        haystack.push(' ');
    }
    let codec: String = text(f, "acodec").to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect();
    haystack.contains("atmos") || ["eac3", "ec3"].contains(&codec.as_str())
}

// ------------------------------------------------------------------ analysis

#[derive(Clone, Debug, Default)]
pub struct StreamInfo {
    pub format_id: String,
    pub ext: String,
    pub kind: &'static str,
    pub codec: String,
    pub detail: String,
    pub bitrate: f64,
    pub size: f64,
    pub atmos: bool,
    pub line: String,
}

#[derive(Clone, Debug, Default)]
pub struct Analysis {
    pub title: String,
    pub uploader: String,
    pub duration_text: String,
    pub duration_seconds: f64,
    pub thumbnail: String,
    pub webpage_url: String,
    pub safe_filename: String,
    pub audio_kbps: f64,
    pub audio_codec: String,
    pub audio_size: String,
    pub audio_sample_rate: u64,
    pub audio_channels: u64,
    pub video_bitrate: f64,
    pub atmos: bool,
    pub video_height: u32,
    pub video_fps: f64,
    pub video_codec: String,
    pub video_size: String,
    pub formats_count: usize,
    pub audio_count: usize,
    pub video_count: usize,
    pub long_warning: bool,
    pub streams: Vec<StreamInfo>,
}

pub fn parse_analysis(info: &Value, url: &str, max_minutes: u32) -> Analysis {
    let formats: Vec<&Value> = info.get("formats").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let audios: Vec<&Value> = formats.iter().copied().filter(|f| is_real(&f["acodec"])).collect();
    let videos: Vec<&Value> = formats.iter().copied().filter(|f| is_real(&f["vcodec"])).collect();
    let abr = |f: &Value| if num(f, "abr") > 0.0 { num(f, "abr") } else { num(f, "tbr") };
    let size_of = |f: &Value| if num(f, "filesize") > 0.0 { num(f, "filesize") } else { num(f, "filesize_approx") };

    let best_audio = audios.iter().copied().max_by(|a, b| abr(a).total_cmp(&abr(b)));
    let best_video = videos.iter().copied().max_by(|a, b| {
        (num(a, "height"), num(a, "fps"), num(a, "tbr"))
            .partial_cmp(&(num(b, "height"), num(b, "fps"), num(b, "tbr")))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut streams: Vec<StreamInfo> = audios
        .iter()
        .chain(videos.iter())
        .map(|f| {
            let is_video = is_real(&f["vcodec"]);
            let height = num(f, "height") as u32;
            StreamInfo {
                format_id: text(f, "format_id"),
                ext: text(f, "ext"),
                kind: if is_video { "video" } else { "audio" },
                codec: if is_video { text(f, "vcodec") } else { text(f, "acodec") },
                detail: if is_video {
                    let fps = num(f, "fps");
                    if height > 0 { format!("{height}p{}", if fps > 0.0 { format!(" {fps:.0}fps") } else { String::new() }) } else { "video".into() }
                } else if num(f, "abr") > 0.0 || num(f, "tbr") > 0.0 {
                    format!("{:.0} kbps", abr(f))
                } else {
                    "audio".into()
                },
                bitrate: num(f, "tbr"),
                size: size_of(f),
                atmos: supports_atmos(f),
                line: {
                    let rate = if num(f, "tbr") > 0.0 { format!("{:.0}k", num(f, "tbr")) } else { String::new() };
                    let asr = if num(f, "asr") > 0.0 { format!("{:.0} Hz", num(f, "asr")) } else { String::new() };
                    let res = if height > 0 {
                        let fps = if num(f, "fps") > 0.0 { format!(" {:.0}fps", num(f, "fps")) } else { String::new() };
                        format!("{}x{height}{fps}", num(f, "width") as u32)
                    } else {
                        "audio".to_string()
                    };
                    format!(
                        "{} | {} | {} | {} | {} | {}{} {} {}",
                        if is_video { "video" } else { "audio" },
                        text(f, "format_id"),
                        text(f, "ext"),
                        res,
                        if is_video { text(f, "vcodec") } else { "no video".into() },
                        if is_real(&f["acodec"]) { text(f, "acodec") } else { "no audio".into() },
                        if supports_atmos(f) { " | Dolby Atmos" } else { "" },
                        rate,
                        asr
                    )
                },
            }
        })
        .collect();
    streams.sort_by(|a, b| {
        let key = |s: &StreamInfo| (s.kind == "video", s.bitrate as i64);
        key(b).cmp(&key(a))
    });
    streams.truncate(60);

    let duration = num(info, "duration");
    let title = info.get("title").and_then(Value::as_str).filter(|t| !t.is_empty()).unwrap_or("Untitled").to_string();
    Analysis {
        safe_filename: sanitize_filename(&title),
        title,
        uploader: ["uploader", "channel"]
            .iter()
            .map(|k| text(info, k))
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown".into()),
        duration_text: format_duration(duration),
        duration_seconds: duration,
        thumbnail: text(info, "thumbnail"),
        webpage_url: { let w = text(info, "webpage_url"); if w.is_empty() { url.to_string() } else { w } },
        audio_kbps: best_audio.map(abr).unwrap_or(0.0),
        audio_codec: best_audio.map(|f| text(f, "acodec")).unwrap_or_default(),
        audio_size: best_audio.map(|f| format_size(size_of(f))).unwrap_or_default(),
        audio_sample_rate: best_audio.map(|f| num(f, "asr") as u64).unwrap_or(0),
        audio_channels: best_audio.map(|f| num(f, "audio_channels") as u64).unwrap_or(0),
        video_bitrate: best_video.map(|f| if num(f, "vbr") > 0.0 { num(f, "vbr") } else { num(f, "tbr") }).unwrap_or(0.0),
        atmos: audios.iter().any(|f| supports_atmos(f)),
        video_height: best_video.map(|f| num(f, "height") as u32).unwrap_or(0),
        video_fps: best_video.map(|f| num(f, "fps")).unwrap_or(0.0),
        video_codec: best_video.map(|f| text(f, "vcodec")).unwrap_or_default(),
        video_size: best_video.map(|f| format_size(size_of(f))).unwrap_or_default(),
        formats_count: formats.len(),
        audio_count: audios.len(),
        video_count: videos.len(),
        long_warning: duration > 0.0 && duration > max_minutes as f64 * 60.0,
        streams,
    }
}

// ------------------------------------------------------------------ cookies

#[derive(Clone, Debug, Default)]
pub struct CookieOpts {
    pub use_browser: bool,
    pub browser: String,
    pub file: String,
}

const COOKIE_BROWSERS: [&str; 7] = ["brave", "chrome", "edge", "firefox", "chromium", "opera", "vivaldi"];
const AUTH_HINTS: [&str; 14] = [
    "sign in", "sign-in", "signin", "log in", "log-in", "login", "authentication required", "confirm your age",
    "age restricted", "age-restricted", "members only", "members-only", "private video", "account verification",
];

pub fn needs_login(error: &str) -> bool {
    let e = error.to_lowercase();
    AUTH_HINTS.iter().any(|h| e.contains(h)) || e.contains("cookies required") || e.contains("cookie required")
}

fn browser_roots(browser: &str) -> Vec<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    match browser {
        "brave" => vec![local.join("BraveSoftware").join("Brave-Browser").join("User Data")],
        "chrome" => vec![local.join("Google").join("Chrome").join("User Data")],
        "edge" => vec![local.join("Microsoft").join("Edge").join("User Data")],
        "firefox" => vec![roaming.join("Mozilla").join("Firefox").join("Profiles")],
        "chromium" => vec![local.join("Chromium").join("User Data")],
        "opera" => vec![roaming.join("Opera Software").join("Opera Stable")],
        "vivaldi" => vec![local.join("Vivaldi").join("User Data")],
        _ => vec![],
    }
}

fn is_chromium_profile(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "default" || lower.strip_prefix("profile ").map(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).unwrap_or(false)
}

fn cookie_db_exists(profile: &Path, browser: &str) -> bool {
    if browser == "firefox" {
        profile.join("cookies.sqlite").is_file()
    } else {
        profile.join("Cookies").is_file() || profile.join("Network").join("Cookies").is_file()
    }
}

fn sub_dirs(root: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(root)
        .map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

fn browser_has_cookies(browser: &str) -> bool {
    browser_roots(browser).iter().filter(|r| r.is_dir()).any(|root| {
        if browser == "firefox" {
            return sub_dirs(root).iter().any(|p| cookie_db_exists(p, browser));
        }
        cookie_db_exists(root, browser)
            || sub_dirs(root).iter().any(|p| {
                p.file_name().map(|n| is_chromium_profile(&n.to_string_lossy())).unwrap_or(false) && cookie_db_exists(p, browser)
            })
    })
}

fn browser_profiles(browser: &str) -> Vec<Option<String>> {
    if !browser_has_cookies(browser) {
        return vec![];
    }
    let mut profiles: Vec<String> = Vec::new();
    for root in browser_roots(browser).iter().filter(|r| r.exists()) {
        for p in sub_dirs(root) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let ok = if browser == "firefox" { cookie_db_exists(&p, browser) } else { is_chromium_profile(&name) && cookie_db_exists(&p, browser) };
            if ok && !profiles.contains(&name) {
                profiles.push(name);
            }
        }
    }
    if profiles.is_empty() { vec![None] } else { profiles.into_iter().map(Some).collect() }
}

fn browser_running(browser: &str) -> bool {
    let exe = match browser {
        "edge" => "msedge.exe".to_string(),
        other => format!("{other}.exe"),
    };
    tools::cmd("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {exe}"), "/FO", "CSV", "/NH"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&exe))
        .unwrap_or(false)
}

pub fn cookie_attempts(source: &str) -> Vec<(String, Option<String>)> {
    let source = source.to_lowercase();
    let browsers: Vec<String> = if source != "auto" && !source.is_empty() {
        vec![source.clone()]
    } else {
        let detected: Vec<String> = COOKIE_BROWSERS.iter().filter(|b| browser_has_cookies(b)).map(|b| b.to_string()).collect();
        if detected.is_empty() { COOKIE_BROWSERS.iter().map(|b| b.to_string()).collect() } else { detected }
    };
    let explicit = source != "auto" && !source.is_empty();
    let mut out = Vec::new();
    for b in browsers {
        let mut profiles = browser_profiles(&b);
        if profiles.is_empty() && explicit {
            profiles = vec![None];
        }
        out.extend(profiles.into_iter().map(|p| (b.clone(), p)));
    }
    out
}

type Log<'a> = &'a (dyn Fn(&str) + Sync);

/// Run `attempt` plain first. If the error looks like it needs a login, retry with the cookie
/// file and then with each installed browser's cookies.
fn with_cookie_fallback<T>(
    cookies: &CookieOpts,
    log: Log,
    cancelled: &dyn Fn() -> bool,
    mut attempt: impl FnMut(&[String]) -> Result<T, String>,
) -> Result<T, String> {
    let first = match attempt(&[]) {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    let file = cookies.file.trim().to_string();
    if cancelled() || !needs_login(&first) || (!cookies.use_browser && file.is_empty()) {
        return Err(first);
    }
    let mut failures: Vec<String> = Vec::new();
    if !file.is_empty() {
        if Path::new(&file).is_file() {
            log("Retrying with your cookies file...");
            match attempt(&["--cookies".to_string(), file.clone()]) {
                Ok(v) => return Ok(v),
                Err(e) => failures.push(format!("cookie file: {e}")),
            }
        } else {
            failures.push(format!("cookie file not found: {file}"));
        }
    }
    if cookies.use_browser {
        for (browser, profile) in cookie_attempts(&cookies.browser) {
            if cancelled() {
                break;
            }
            let label = profile.as_ref().map(|p| format!("{browser}/{p}")).unwrap_or_else(|| browser.clone());
            if browser_running(&browser) {
                let name = browser[..1].to_uppercase() + &browser[1..];
                let message = format!("{name} is still running. Close {name} completely and retry so its cookie database can be copied safely.");
                log(&message);
                failures.push(format!("{label}: {message}"));
                continue;
            }
            log(&format!("Retrying with {label} browser cookies..."));
            let spec = profile.as_ref().map(|p| format!("{browser}:{p}")).unwrap_or_else(|| browser.clone());
            match attempt(&["--cookies-from-browser".to_string(), spec]) {
                Ok(v) => return Ok(v),
                Err(e) => failures.push(format!("{label}: {e}")),
            }
        }
    }
    if failures.is_empty() {
        Err(first)
    } else {
        Err(format!("{first} Cookie retries: {}.", failures.join("; ")))
    }
}

fn js_args() -> Vec<String> {
    match tools::js_runtime() {
        Some((name, path)) => vec!["--js-runtimes".into(), format!("{name}:{}", path.display())],
        None => vec![],
    }
}

fn clean_error(stderr: &str) -> String {
    let line = stderr
        .lines()
        .rev()
        .find(|l| l.contains("ERROR"))
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("yt-dlp failed without a message.");
    let line = line.trim();
    line.split_once("ERROR:").map(|(_, rest)| rest.trim()).unwrap_or(line).to_string()
}

/// Plain-language explanation for common analysis failures: (summary, guidance).
pub fn describe_analysis_error(detail: &str) -> (&'static str, &'static str) {
    let d = detail.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| d.contains(w));
    if has(&["javascript runtime", "js challenge", "yt-dlp-ejs", "challenge solver"]) {
        ("YouTube extraction support is missing.", "Update yt-dlp in Settings. YouTube also needs Deno 2.3+ or Node.js 22+ on PATH; restart the app after installing it.")
    } else if has(&["video is not available", "video is unavailable", "private video"]) {
        ("This video cannot be accessed.", "Check that the URL is correct and that the video is public, still online, and available in your region.")
    } else if has(&["age-restricted", "age restricted", "confirm your age", "inappropriate for certain audiences"]) {
        ("This video is age-restricted.", "YouTube requires an authenticated, age-verified account. Try another accessible video.")
    } else if has(&["not available in your country", "geo restrict", "geo-restrict", "country restriction"]) {
        ("This video is region-restricted.", "The uploader or YouTube blocks it in this region. Try a different link that is available here.")
    } else if has(&["sign in to confirm", "login required", "authentication required", "members only", "members-only", "private"]) {
        ("This video requires sign-in or membership.", "MusicXCST cannot access protected content without an authenticated session. Try a public link, or import a cookies file in Settings.")
    } else if has(&["captcha", "bot", "automated", "too many requests", "rate limit", "rate-limit"]) {
        ("YouTube temporarily blocked the request.", "Wait a few minutes, avoid repeated retries, and try again with a normal public link.")
    } else if has(&["timed out", "time out", "connection reset", "connection refused", "name resolution", "network is unreachable", "temporary failure"]) {
        ("The network request failed.", "Check your internet connection, firewall, VPN and proxy settings, then retry.")
    } else if has(&["cookie", "database is locked", "could not find"]) {
        ("Browser cookies could not be read.", "Close every browser window, make sure you are signed in to the site in at least one detected browser, then retry.")
    } else if has(&["unsupported url", "no suitable extractor", "not a valid url"]) {
        ("This link format is not supported.", "Paste the full URL of the track or video instead of a search page or shortened text.")
    } else if has(&["ffmpeg", "ffprobe"]) {
        ("Media processing support is missing.", "Install or update FFmpeg from Settings before converting or merging this media.")
    } else {
        ("The link could not be analyzed.", "Check the URL and try again. If it still fails, open the activity log for technical details.")
    }
}

pub fn analyze(url: &str, ytdlp: &Path, cookies: &CookieOpts, max_minutes: u32, log: Log) -> Result<Analysis, String> {
    if !validate_url(url) {
        return Err("Enter a valid http or https URL.".into());
    }
    let json = with_cookie_fallback(cookies, log, &|| false, |extra| {
        let mut c = tools::cmd(ytdlp);
        c.args(["--ignore-config", "-J", "--no-playlist", "--no-warnings", "--no-colors"]);
        c.args(js_args()).args(extra).arg("--").arg(url.trim());
        let out = c.output().map_err(|e| format!("Could not start yt-dlp: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(clean_error(&String::from_utf8_lossy(&out.stderr)))
        }
    })?;
    let info: Value = serde_json::from_str(&json).map_err(|e| format!("yt-dlp returned unreadable data: {e}"))?;
    Ok(parse_analysis(&info, url.trim(), max_minutes))
}

// ------------------------------------------------------------------ downloads

pub fn build_format_selector(fmt: &str, quality: &str, mode: &str) -> Result<String, String> {
    match mode {
        "audio" => {
            if !AUDIO_FORMATS.contains(&fmt) {
                return Err(format!("Unsupported audio format: {fmt}"));
            }
            Ok("bestaudio/best".into())
        }
        "video" | "video-audio" => {
            if !VIDEO_FORMATS.contains(&fmt) {
                return Err(format!("Unsupported video format: {fmt}"));
            }
            if !VIDEO_QUALITIES.contains(&quality) {
                return Err(format!("Unsupported video quality: {quality}"));
            }
            let limit = if quality == "best" { String::new() } else { format!("[height<={quality}]") };
            Ok(if mode == "video" {
                format!("bestvideo{limit}/bestvideo/best")
            } else {
                format!("bestvideo{limit}+bestaudio/best{limit}")
            })
        }
        other => Err(format!("Unsupported download mode: {other}")),
    }
}

#[derive(Clone, Debug)]
pub struct DownloadRequest {
    pub url: String,
    pub mode: String,
    pub format: String,
    pub quality: String,
    pub output_dir: PathBuf,
    pub filename: String,
    pub overwrite: bool,
    pub cookies: CookieOpts,
    pub ffmpeg_dir: PathBuf,
    pub ytdlp: PathBuf,
}

#[derive(Clone, Debug)]
pub enum Event {
    Progress { percent: f32, speed: String, eta: String, stage: String, detail: String },
    Log(String),
    Done(PathBuf),
    Failed(String),
    Cancelled,
}

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;

/// The file name stem and the final path for a request.
pub fn target_path(req: &DownloadRequest) -> (String, PathBuf) {
    let wanted = sanitize_filename(&req.filename);
    let suffix = format!(".{}", req.format);
    let stem = wanted.strip_suffix(&suffix).filter(|s| !s.is_empty()).unwrap_or(&wanted).to_string();
    let path = req.output_dir.join(format!("{stem}{suffix}"));
    (stem, path)
}

pub fn kill_tree(pid: u32) {
    let _ = tools::cmd("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
}

/// `MXC|downloaded|total|estimate|speed|eta` lines come from our --progress-template.
pub fn parse_progress_line(line: &str) -> Option<(f64, f64, Option<f64>, Option<f64>)> {
    let rest = line.trim().strip_prefix("MXC|")?;
    let parts: Vec<&str> = rest.split('|').collect();
    if parts.len() < 5 {
        return None;
    }
    let n = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    let downloaded = n(parts[0]).unwrap_or(0.0);
    let total = n(parts[1]).or_else(|| n(parts[2])).unwrap_or(0.0);
    Some((downloaded, total, n(parts[3]), n(parts[4])))
}

fn format_speed(bytes_per_s: f64) -> String {
    format!("{}/s", tools::human_bytes(bytes_per_s as u64))
}

fn format_eta(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

pub fn run_download(req: DownloadRequest, cancel: Arc<AtomicBool>, pid: Arc<AtomicU32>, emit: Emit) {
    let result = download_inner(&req, &cancel, &pid, &emit);
    pid.store(0, Ordering::SeqCst);
    match result {
        Ok(path) => emit(Event::Done(path)),
        Err(_) if cancel.load(Ordering::SeqCst) => emit(Event::Cancelled),
        Err(e) => emit(Event::Failed(e)),
    }
}

fn download_inner(req: &DownloadRequest, cancel: &Arc<AtomicBool>, pid: &Arc<AtomicU32>, emit: &Emit) -> Result<PathBuf, String> {
    let selector = build_format_selector(&req.format, &req.quality, &req.mode)?;
    std::fs::create_dir_all(&req.output_dir).map_err(|e| format!("Could not create the output folder: {e}"))?;
    let (stem, target) = target_path(req);
    if target.exists() && !req.overwrite {
        return Err(format!(
            "{} already exists. Rename it or confirm overwrite.",
            target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
        ));
    }
    emit(Event::Log(format!("Starting {} download as {} ({}).", req.mode, req.format, req.quality)));
    emit(Event::Progress { percent: 0.0, speed: String::new(), eta: String::new(), stage: "Starting".into(), detail: "Starting download...".into() });

    let log_emit = emit.clone();
    let log = move |m: &str| log_emit(Event::Log(m.to_string()));
    let cancelled = || cancel.load(Ordering::SeqCst);
    with_cookie_fallback(&req.cookies, &log, &cancelled, |extra| run_ytdlp(req, &selector, &stem, extra, cancel, pid, emit))?;

    if target.exists() {
        return Ok(target);
    }
    // yt-dlp may have chosen a different extension; look for the newest file with our stem.
    let newest = std::fs::read_dir(&req.output_dir)
        .ok()
        .into_iter()
        .flat_map(|rd| rd.filter_map(Result::ok))
        .filter(|e| e.file_name().to_string_lossy().starts_with(&format!("{stem}.")))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    Ok(newest.map(|e| e.path()).unwrap_or(target))
}

fn run_ytdlp(
    req: &DownloadRequest,
    selector: &str,
    stem: &str,
    extra: &[String],
    cancel: &Arc<AtomicBool>,
    pid: &Arc<AtomicU32>,
    emit: &Emit,
) -> Result<(), String> {
    let template = req.output_dir.join(format!("{}.%(ext)s", stem.replace('%', "%%")));
    let mut c = tools::cmd(&req.ytdlp);
    c.args(["--ignore-config", "--no-playlist", "--newline", "--no-colors", "-f", selector, "-o"]);
    c.arg(&template);
    c.arg("--ffmpeg-location").arg(&req.ffmpeg_dir);
    c.args(["--progress-template", "download:MXC|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s"]);
    if req.overwrite {
        c.arg("--force-overwrites");
    }
    if req.mode == "audio" {
        c.args(["-x", "--audio-format", &req.format, "--audio-quality", if req.quality == "audio-small" { "5" } else { "0" }]);
    } else {
        c.args(["--merge-output-format", &req.format, "--remux-video", &req.format]);
        if req.mode == "video" {
            c.arg("-k");
        }
    }
    c.args(js_args()).args(extra).arg("--").arg(&req.url);
    c.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());

    let mut child = c.spawn().map_err(|e| format!("Could not start yt-dlp: {e}"))?;
    pid.store(child.id(), Ordering::SeqCst);
    if cancel.load(Ordering::SeqCst) {
        kill_tree(child.id());
    }

    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let stderr = child.stderr.take();
    let stderr_thread = stderr.map(|s| {
        let errors = errors.clone();
        let emit = emit.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(s);
            let mut raw = Vec::new();
            while reader.read_until(b'\n', &mut raw).map(|n| n > 0).unwrap_or(false) {
                let line = String::from_utf8_lossy(&raw).trim().to_string();
                raw.clear();
                if line.is_empty() {
                    continue;
                }
                emit(Event::Log(line.clone()));
                if let Ok(mut e) = errors.lock() {
                    e.push(line);
                }
            }
        })
    });

    let total_passes = if req.mode == "video-audio" { 2.0 } else { 1.0 };
    let mut pass: i32 = -1;
    if let Some(out) = child.stdout.take() {
        let mut reader = BufReader::new(out);
        let mut raw = Vec::new();
        let mut last_emit = std::time::Instant::now() - std::time::Duration::from_secs(1);
        while reader.read_until(b'\n', &mut raw).map(|n| n > 0).unwrap_or(false) {
            let line = String::from_utf8_lossy(&raw).trim().to_string();
            raw.clear();
            if line.is_empty() {
                continue;
            }
            if let Some((done, total, speed, eta)) = parse_progress_line(&line) {
                if last_emit.elapsed().as_millis() < 80 {
                    continue;
                }
                last_emit = std::time::Instant::now();
                let frac = if total > 0.0 { (done / total).clamp(0.0, 1.0) } else { 0.0 };
                let current = pass.max(0) as f64;
                let overall = ((current.min(total_passes - 1.0) + frac) / total_passes * 94.0) as f32;
                let stage = match (req.mode.as_str(), pass) {
                    ("audio", _) => "Downloading audio",
                    ("video", _) => "Downloading video",
                    (_, 0) | (_, -1) => "Downloading video",
                    _ => "Downloading audio",
                };
                let detail = if total > 0.0 { format!("{} / {}", tools::human_bytes(done as u64), tools::human_bytes(total as u64)) } else { tools::human_bytes(done as u64) };
                emit(Event::Progress {
                    percent: overall,
                    speed: speed.map(format_speed).unwrap_or_default(),
                    eta: eta.map(format_eta).unwrap_or_default(),
                    stage: stage.into(),
                    detail,
                });
                continue;
            }
            if line.starts_with("[download] Destination:") {
                pass += 1;
            }
            let stage = if line.starts_with("[ExtractAudio]") {
                Some(("Converting audio", 96.0))
            } else if line.starts_with("[Merger]") {
                Some(("Merging streams", 96.0))
            } else if line.starts_with("[VideoRemuxer]") {
                Some(("Remuxing", 97.0))
            } else if line.starts_with("[Fixup") {
                Some(("Finalizing file", 98.0))
            } else {
                None
            };
            if let Some((name, percent)) = stage {
                emit(Event::Progress { percent, speed: String::new(), eta: String::new(), stage: name.into(), detail: line.clone() });
            }
            emit(Event::Log(line));
        }
    }

    let status = child.wait().map_err(|e| e.to_string())?;
    pid.store(0, Ordering::SeqCst);
    if let Some(t) = stderr_thread {
        let _ = t.join();
    }
    if cancel.load(Ordering::SeqCst) {
        return Err("Download cancelled.".into());
    }
    if status.success() {
        return Ok(());
    }
    let joined = errors.lock().map(|e| e.join("\n")).unwrap_or_default();
    if joined.trim().is_empty() {
        Err(format!("yt-dlp exited with code {}", status.code().unwrap_or(-1)))
    } else {
        Err(clean_error(&joined))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_validated() {
        assert!(validate_url("https://youtu.be/abc"));
        assert!(validate_url(" http://example.com/x "));
        assert!(!validate_url("ftp://example.com"));
        assert!(!validate_url("https://"));
        assert!(!validate_url("https://exa mple.com"));
    }

    #[test]
    fn filenames_are_safe() {
        assert_eq!(sanitize_filename("AC/DC: Back  in Black?"), "AC_DC_ Back in Black");
        assert_eq!(sanitize_filename("  ..__ "), "download");
        assert_eq!(sanitize_filename(&"a".repeat(300)).chars().count(), 180);
    }

    #[test]
    fn selectors_match_the_python_app() {
        assert_eq!(build_format_selector("mp3", "audio-best", "audio").unwrap(), "bestaudio/best");
        assert_eq!(build_format_selector("mp4", "1080", "video-audio").unwrap(), "bestvideo[height<=1080]+bestaudio/best[height<=1080]");
        assert_eq!(build_format_selector("mkv", "best", "video").unwrap(), "bestvideo/bestvideo/best");
        assert!(build_format_selector("mp3", "best", "video").is_err());
        assert!(build_format_selector("mp4", "999", "video").is_err());
    }

    #[test]
    fn progress_lines_parse() {
        let (d, t, s, e) = parse_progress_line("MXC|1048576|2097152|NA|524288.5|2").unwrap();
        assert_eq!((d, t), (1048576.0, 2097152.0));
        assert_eq!(s, Some(524288.5));
        assert_eq!(e, Some(2.0));
        let (_, t, s, _) = parse_progress_line("MXC|10|None|5000|None|None").unwrap();
        assert_eq!(t, 5000.0);
        assert_eq!(s, None);
        assert!(parse_progress_line("[download] 10%").is_none());
    }

    #[test]
    fn login_errors_are_detected() {
        assert!(needs_login("Sign in to confirm you're not a bot"));
        assert!(needs_login("This video is age-restricted"));
        assert!(!needs_login("HTTP Error 404: Not Found"));
    }

    #[test]
    fn target_path_handles_dots_and_suffix() {
        let req = DownloadRequest {
            url: String::new(), mode: "audio".into(), format: "mp3".into(), quality: "audio-best".into(),
            output_dir: PathBuf::from("C:/x"), filename: "Mr. Blue Sky.mp3".into(), overwrite: false,
            cookies: CookieOpts::default(), ffmpeg_dir: PathBuf::new(), ytdlp: PathBuf::new(),
        };
        let (stem, path) = target_path(&req);
        assert_eq!(stem, "Mr. Blue Sky");
        assert!(path.to_string_lossy().ends_with("Mr. Blue Sky.mp3"));
    }

    #[test]
    fn analysis_picks_best_streams() {
        let info: Value = serde_json::json!({
            "title": "Song: Live", "uploader": "Band", "duration": 125.0,
            "formats": [
                {"format_id": "a1", "ext": "m4a", "acodec": "mp4a", "vcodec": "none", "abr": 128.0},
                {"format_id": "a2", "ext": "webm", "acodec": "opus", "vcodec": "none", "abr": 160.0},
                {"format_id": "v1", "ext": "mp4", "acodec": "none", "vcodec": "avc1", "height": 1080, "fps": 60.0, "tbr": 4000.0},
                {"format_id": "v2", "ext": "mp4", "acodec": "none", "vcodec": "avc1", "height": 720, "fps": 30.0, "tbr": 2000.0}
            ]
        });
        let a = parse_analysis(&info, "https://x", 1);
        assert_eq!(a.audio_kbps, 160.0);
        assert_eq!(a.video_height, 1080);
        assert_eq!(a.audio_count, 2);
        assert_eq!(a.duration_text, "2:05");
        assert!(a.long_warning);
        assert_eq!(a.safe_filename, "Song_ Live");
    }
}
