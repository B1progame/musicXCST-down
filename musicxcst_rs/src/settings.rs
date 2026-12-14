//! Settings and history, stored in the same files the Python app used so nothing is lost on upgrade.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "MusicXCST Downloader";

fn home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"));
    let dir = base.join(APP_NAME);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn default_download_dir() -> PathBuf {
    let downloads = home_dir().join("Downloads");
    if downloads.exists() { downloads } else { home_dir() }
}

pub const AUDIO_FORMATS: [&str; 8] = ["mp3", "ogg", "wav", "flac", "m4a", "opus", "aac", "alac"];
pub const VIDEO_FORMATS: [&str; 7] = ["mp4", "mkv", "webm", "mov", "avi", "m4v", "ts"];
pub const VIDEO_QUALITIES: [&str; 7] = ["best", "2160", "1440", "1080", "720", "480", "360"];
pub const COOKIE_SOURCES: [&str; 8] = ["auto", "chrome", "edge", "firefox", "brave", "chromium", "opera", "vivaldi"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub default_output_folder: String,
    pub default_mode: String,
    pub default_format: String,
    pub default_quality: String,
    pub default_video_quality: String,
    pub accent_color: String,
    pub ffmpeg_mode: String,
    pub custom_ffmpeg_path: String,
    pub max_duration_warning_minutes: u32,
    pub open_folder_after_download: bool,
    pub logging_level: String,
    pub first_run_confirmed: bool,
    pub ui_theme: String,
    pub motion_enabled: bool,
    pub show_start_screen: bool,
    pub use_browser_cookies: bool,
    pub browser_cookie_source: String,
    pub cookie_file_path: String,
    pub rainbow_accent: bool,
    pub auto_update_ytdlp: bool,
    pub settings_version: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_output_folder: default_download_dir().to_string_lossy().into_owned(),
            default_mode: "audio".into(),
            default_format: "mp3".into(),
            default_quality: "audio-best".into(),
            default_video_quality: "best".into(),
            accent_color: "#56f0ff".into(),
            ffmpeg_mode: "system".into(),
            custom_ffmpeg_path: String::new(),
            max_duration_warning_minutes: 60,
            open_folder_after_download: false,
            logging_level: "INFO".into(),
            first_run_confirmed: false,
            ui_theme: "classic".into(),
            motion_enabled: true,
            show_start_screen: true,
            use_browser_cookies: true,
            browser_cookie_source: "auto".into(),
            cookie_file_path: String::new(),
            rainbow_accent: false,
            auto_update_ytdlp: true,
            settings_version: 4,
        }
    }
}

impl Settings {
    /// Clamp every enumerated value to something the app understands.
    pub fn normalize(&mut self) {
        if !["audio", "video", "video-audio"].contains(&self.default_mode.as_str()) {
            self.default_mode = "audio".into();
        }
        if !AUDIO_FORMATS.contains(&self.default_format.as_str()) && !VIDEO_FORMATS.contains(&self.default_format.as_str()) {
            self.default_format = "mp3".into();
        }
        if !["audio-best", "audio-small"].contains(&self.default_quality.as_str()) {
            self.default_quality = "audio-best".into();
        }
        if !VIDEO_QUALITIES.contains(&self.default_video_quality.as_str()) {
            self.default_video_quality = "best".into();
        }
        if !["system", "custom", "managed"].contains(&self.ffmpeg_mode.as_str()) {
            self.ffmpeg_mode = "system".into();
        }
        if !COOKIE_SOURCES.contains(&self.browser_cookie_source.as_str()) {
            self.browser_cookie_source = "auto".into();
        }
        if parse_hex(&self.accent_color).is_none() {
            self.accent_color = "#56f0ff".into();
        }
        self.max_duration_warning_minutes = self.max_duration_warning_minutes.clamp(1, 1440);
        self.settings_version = 4;
    }
}

pub fn parse_hex(hex: &str) -> Option<[u8; 3]> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

/// Appends a line to logs/musicxcst.log when its level is at or above the configured one.
pub fn log_to_file(level: &str, configured: &str, message: &str) {
    let rank = |l: &str| match l.to_uppercase().as_str() {
        "DEBUG" => 0,
        "INFO" => 1,
        "WARNING" => 2,
        _ => 3,
    };
    if rank(level) < rank(configured) {
        return;
    }
    let dir = app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("musicxcst.log")) {
        use std::io::Write;
        let _ = writeln!(file, "{} {:<7} {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), level.to_uppercase(), message);
    }
}

pub fn history_path() -> PathBuf {
    app_data_dir().join("history.json")
}

pub fn load_settings() -> Settings {
    load_settings_from(&settings_path())
}

pub fn load_settings_from(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else { return Settings::default() };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text) else { return Settings::default() };
    // The Python app wrote null for unset values; treat those as "use the default".
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null());
    }
    let mut settings: Settings = serde_json::from_value(value).unwrap_or_default();
    settings.normalize();
    settings
}

pub fn save_settings(settings: &Settings) {
    save_settings_to(&settings_path(), settings);
}

pub fn save_settings_to(path: &Path, settings: &Settings) {
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        write_atomic(path, &text);
    }
}

fn write_atomic(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::write(path, text);
        let _ = std::fs::remove_file(&tmp);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryItem {
    pub title: String,
    pub source_url: String,
    pub selected_format: String,
    pub output_path: String,
    pub status: String,
    pub date_time: String,
}

impl HistoryItem {
    pub fn now(title: &str, source_url: &str, selected_format: &str, output_path: &str, status: &str) -> Self {
        Self {
            title: title.into(),
            source_url: source_url.into(),
            selected_format: selected_format.into(),
            output_path: output_path.into(),
            status: status.into(),
            date_time: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        }
    }

    /// "2026-12-13 14:05" for display.
    pub fn pretty_time(&self) -> String {
        let t = &self.date_time;
        if t.len() >= 16 { t[..16].replace('T', " ") } else { t.clone() }
    }
}

pub fn load_history() -> Vec<HistoryItem> {
    let Ok(text) = std::fs::read_to_string(history_path()) else { return Vec::new() };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_history(items: &[HistoryItem]) {
    if let Ok(text) = serde_json::to_string_pretty(items) {
        write_atomic(&history_path(), &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parses() {
        assert_eq!(parse_hex("#56f0ff"), Some([0x56, 0xf0, 0xff]));
        assert_eq!(parse_hex("nope"), None);
    }

    #[test]
    fn normalize_repairs_bad_values() {
        let mut s = Settings { default_mode: "x".into(), ffmpeg_mode: "y".into(), accent_color: "z".into(), ..Default::default() };
        s.normalize();
        assert_eq!(s.default_mode, "audio");
        assert_eq!(s.ffmpeg_mode, "system");
        assert_eq!(s.accent_color, "#56f0ff");
    }

    #[test]
    fn python_settings_with_nulls_load() {
        let dir = std::env::temp_dir().join("mxc-settings-test");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{"default_format":"flac","cookie_file_path":null,"ui_theme":"aurora","unknown":1}"#).unwrap();
        let s = load_settings_from(&file);
        assert_eq!(s.default_format, "flac");
        assert_eq!(s.cookie_file_path, "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
