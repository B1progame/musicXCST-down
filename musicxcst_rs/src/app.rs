//! Application state, background workers and the window frame (sidebar, splash, toasts).

use crate::browser::{self, Browser, BrowserEvent};
use crate::engine::{self, Analysis, CookieOpts, DownloadRequest, Event};
use crate::fx::{self, Icon, Pal};
use crate::settings::{self, HistoryItem, Settings};
use crate::tools::{self, ToolsStatus};
use crate::update::{self, UpdateInfo};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Frame, Id, LayerId, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, TextureHandle, Vec2,
};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const SPLASH_SECONDS: f32 = 2.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Download,
    Web,
    History,
    Settings,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Ytdlp,
    Ffmpeg,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Good,
    Error,
}

pub struct Toast {
    pub text: String,
    pub kind: ToastKind,
    pub born: Instant,
}

pub enum Msg {
    Analysis { url: String, result: Result<Analysis, String> },
    Thumb(egui::ColorImage),
    Dl(Event),
    ToolProgress { frac: f32, text: String },
    ToolDone { which: Tool, result: Result<String, String> },
    Tools(ToolsStatus),
    AppUpdate(Result<UpdateInfo, String>),
    YtLatest(Result<String, String>),
    Fonts(Vec<(String, Vec<u8>)>),
    Log(String),
    Browser(BrowserEvent),
    AppUpdateProgress { frac: f32, text: String },
    AppUpdateFailed(String),
}

#[derive(Default)]
pub struct DlState {
    pub running: bool,
    pub percent: f32,
    pub speed: String,
    pub eta: String,
    pub stage: String,
    pub detail: String,
    pub done: Option<PathBuf>,
    pub error: Option<String>,
    pub started: Option<Instant>,
    pub finished: Option<Instant>,
}

pub struct Installing {
    pub which: Tool,
    pub frac: f32,
    pub text: String,
}

pub struct App {
    pub ctx: egui::Context,
    pub settings: Settings,
    pub saved: Settings,
    pub history: Vec<HistoryItem>,
    pub tab: Tab,
    pub last_tab: Tab,
    pub tab_since: Instant,
    pub born: Instant,
    pub pal: Pal,
    pub t: f32,

    pub url: String,
    pub url_id: Id,
    pub focus_url: bool,
    pub analyzing: bool,
    pub analyze_since: Instant,
    pub analysis: Option<Analysis>,
    pub analysis_url: String,
    pub analysis_since: Instant,
    pub thumb: Option<TextureHandle>,
    pub mode: String,
    pub format: String,
    pub audio_quality: String,
    pub video_quality: String,
    pub folder: String,
    pub filename: String,
    pub legal: bool,
    pub overwrite: bool,

    pub dl: DlState,
    pub cancel: Arc<AtomicBool>,
    pub pid: Arc<AtomicU32>,
    pub burst_at: Option<Instant>,
    pub ring_center: Option<Pos2>,
    pub log: Vec<String>,
    pub show_log: bool,

    pub tools: ToolsStatus,
    pub tools_loaded: bool,
    pub installing: Option<Installing>,
    pub install_queue: Vec<Tool>,
    pub ytdlp_latest: Option<String>,
    pub ytdlp_check_error: Option<String>,
    pub app_update: Option<UpdateInfo>,
    pub app_update_error: Option<String>,
    pub checking_update: bool,
    pub ffmpeg_test: Option<String>,

    pub toasts: Vec<Toast>,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub fonts: FontDefinitions,
    /// Debug builds only: fake data for screenshots; nothing is saved while it is on.
    pub demo: bool,
    pub shot_requested: bool,
    pub browser: Option<Browser>,
    pub browser_error: Option<String>,
    pub web_address: String,
    pub web_find: String,
    pub web_find_open: bool,
    pub web_loading: bool,
    pub web_zoom_pct: u32,
    pub web_rect: Option<Rect>,
    pub app_updating: Option<(f32, String)>,
    pub analysis_error: Option<(String, String, String)>,
    pub focus_web_address: bool,
    pub nav: [f32; 4],
    pub want_browser: bool,
    pub pending_url: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        let fonts = install_fonts(&ctx);
        apply_theme(&ctx);
        #[cfg(windows)]
        style_title_bar(cc);

        let mut settings = settings::load_settings();
        settings.normalize();
        let (tx, rx) = channel();
        let now = Instant::now();

        let mode = settings.default_mode.clone();
        let format = if mode == "audio" {
            if settings::AUDIO_FORMATS.contains(&settings.default_format.as_str()) { settings.default_format.clone() } else { "mp3".into() }
        } else if settings::VIDEO_FORMATS.contains(&settings.default_format.as_str()) {
            settings.default_format.clone()
        } else {
            "mp4".into()
        };

        let app = Self {
            pal: Pal::new(&settings.accent_color, 0.0, settings.rainbow_accent),
            folder: settings.default_output_folder.clone(),
            audio_quality: settings.default_quality.clone(),
            video_quality: settings.default_video_quality.clone(),
            saved: settings.clone(),
            settings,
            history: settings::load_history(),
            tab: Tab::Download,
            last_tab: Tab::Download,
            tab_since: now,
            born: now,
            t: 0.0,
            url: String::new(),
            url_id: Id::new("url_input"),
            focus_url: true,
            analyzing: false,
            analyze_since: now,
            analysis: None,
            analysis_url: String::new(),
            analysis_since: now,
            thumb: None,
            mode,
            format,
            filename: String::new(),
            legal: false,
            overwrite: false,
            dl: DlState::default(),
            cancel: Arc::new(AtomicBool::new(false)),
            pid: Arc::new(AtomicU32::new(0)),
            burst_at: None,
            ring_center: None,
            log: Vec::new(),
            show_log: false,
            tools: ToolsStatus::default(),
            tools_loaded: false,
            installing: None,
            install_queue: Vec::new(),
            ytdlp_latest: None,
            ytdlp_check_error: None,
            app_update: None,
            app_update_error: None,
            checking_update: false,
            ffmpeg_test: None,
            toasts: Vec::new(),
            tx,
            rx,
            fonts,
            demo: false,
            shot_requested: false,
            browser: None,
            browser_error: None,
            web_address: browser::HOME.to_string(),
            web_find: String::new(),
            web_find_open: false,
            web_loading: false,
            web_zoom_pct: 100,
            web_rect: None,
            app_updating: None,
            analysis_error: None,
            focus_web_address: false,
            nav: [0.0, 44.0, 0.0, 0.0],
            want_browser: false,
            pending_url: None,
            ctx,
        };
        let mut app = app;
        #[cfg(debug_assertions)]
        app.apply_demo();
        tools::remove_python_leftovers();
        app.refresh_tools();
        app.check_updates_in_background();
        app.load_cjk_fonts();
        app
    }

    // ------------------------------------------------------------ background work

    fn spawn<F: FnOnce(Sender<Msg>, egui::Context) + Send + 'static>(&self, work: F) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || work(tx, ctx));
    }

    pub fn refresh_tools(&self) {
        let (mode, custom) = (self.settings.ffmpeg_mode.clone(), self.settings.custom_ffmpeg_path.clone());
        self.spawn(move |tx, ctx| {
            let _ = tx.send(Msg::Tools(tools::probe_all(&mode, &custom)));
            ctx.request_repaint();
        });
    }

    pub fn check_updates_in_background(&self) {
        self.spawn(|tx, ctx| {
            let _ = tx.send(Msg::AppUpdate(update::check(VERSION)));
            ctx.request_repaint();
            let _ = tx.send(Msg::YtLatest(tools::latest_ytdlp_version()));
            ctx.request_repaint();
        });
    }

    pub fn recheck_updates(&mut self) {
        self.checking_update = true;
        self.app_update_error = None;
        self.ytdlp_check_error = None;
        self.check_updates_in_background();
    }

    /// Reads big CJK fonts off the UI thread so titles in any script render.
    fn load_cjk_fonts(&self) {
        self.spawn(|tx, ctx| {
            let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:/Windows")).join("Fonts");
            let mut found = Vec::new();
            for file in ["YuGothR.ttc", "msyh.ttc", "malgun.ttf", "seguisym.ttf"] {
                if let Ok(bytes) = std::fs::read(root.join(file)) {
                    found.push((file.to_string(), bytes));
                }
            }
            if !found.is_empty() {
                let _ = tx.send(Msg::Fonts(found));
                ctx.request_repaint();
            }
        });
    }

    pub fn toast(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast { text: text.into(), kind, born: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn push_log(&mut self, line: String) {
        let level = if line.to_lowercase().contains("fail") || line.starts_with("ERROR") { "ERROR" } else { "INFO" };
        settings::log_to_file(level, &self.settings.logging_level, &line);
        let stamp = chrono::Local::now().format("%H:%M:%S");
        let line = format!("[{stamp}] {line}");
        self.log.push(line);
        if self.log.len() > 500 {
            self.log.drain(0..100);
        }
    }

    pub fn start_analyze(&mut self) {
        let url = self.url.trim().to_string();
        if self.analyzing {
            return;
        }
        if !engine::validate_url(&url) {
            self.toast("Enter a valid http or https link.", ToastKind::Error);
            return;
        }
        let Some(ytdlp) = self.tools.ytdlp.clone() else {
            self.toast("yt-dlp is not installed yet. Use the setup card to install it.", ToastKind::Error);
            return;
        };
        self.analyzing = true;
        self.analysis_error = None;
        self.analyze_since = Instant::now();
        self.analysis = None;
        self.thumb = None;
        self.dl = DlState::default();
        let cookies = self.cookie_opts();
        let max = self.settings.max_duration_warning_minutes;
        self.push_log(format!("Analyzing {url}"));
        self.spawn(move |tx, ctx| {
            let log_tx = tx.clone();
            let log_ctx = ctx.clone();
            let log = move |m: &str| {
                let _ = log_tx.send(Msg::Log(m.to_string()));
                log_ctx.request_repaint();
            };
            let result = engine::analyze(&url, &ytdlp, &cookies, max, &log);
            let thumb_url = result.as_ref().ok().map(|a| a.thumbnail.clone()).unwrap_or_default();
            let _ = tx.send(Msg::Analysis { url, result });
            ctx.request_repaint();
            if !thumb_url.is_empty() {
                if let Some(img) = fetch_thumbnail(&thumb_url) {
                    let _ = tx.send(Msg::Thumb(img));
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn cookie_opts(&self) -> CookieOpts {
        CookieOpts {
            use_browser: self.settings.use_browser_cookies,
            browser: self.settings.browser_cookie_source.clone(),
            file: self.settings.cookie_file_path.clone(),
        }
    }

    pub fn can_download(&self) -> Result<(), &'static str> {
        if self.dl.running {
            return Err("A download is already running.");
        }
        if self.analysis.is_none() || self.analysis_url != self.url.trim() {
            return Err("Analyze this exact link first.");
        }
        if self.tools.ytdlp.is_none() {
            return Err("yt-dlp is missing.");
        }
        if !self.tools.ffmpeg.ready {
            return Err("FFmpeg is missing.");
        }
        if !self.legal {
            return Err("Confirm you have the right to download this content.");
        }
        if self.filename.trim().is_empty() {
            return Err("Enter a file name.");
        }
        Ok(())
    }

    pub fn start_download(&mut self) {
        if let Err(reason) = self.can_download() {
            self.toast(reason, ToastKind::Error);
            return;
        }
        let Some(ytdlp) = self.tools.ytdlp.clone() else { return };
        let ffmpeg_dir = self.tools.ffmpeg.ffmpeg.as_ref().and_then(|p| p.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
        let quality = if self.mode == "audio" { self.audio_quality.clone() } else { self.video_quality.clone() };
        let req = DownloadRequest {
            url: self.url.trim().to_string(),
            mode: self.mode.clone(),
            format: self.format.clone(),
            quality,
            output_dir: PathBuf::from(self.folder.trim()),
            filename: self.filename.clone(),
            overwrite: self.overwrite,
            cookies: self.cookie_opts(),
            ffmpeg_dir,
            ytdlp,
        };
        if self.settings.default_output_folder != self.folder {
            self.settings.default_output_folder = self.folder.clone();
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.dl = DlState { running: true, stage: "Starting".into(), started: Some(Instant::now()), ..Default::default() };
        self.burst_at = None;
        let (cancel, pid) = (self.cancel.clone(), self.pid.clone());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let emit: engine::Emit = Arc::new(move |event| {
            let _ = tx.send(Msg::Dl(event));
            ctx.request_repaint();
        });
        std::thread::spawn(move || engine::run_download(req, cancel, pid, emit));
    }

    pub fn cancel_download(&mut self) {
        if !self.dl.running {
            return;
        }
        self.cancel.store(true, Ordering::SeqCst);
        let pid = self.pid.load(Ordering::SeqCst);
        if pid != 0 {
            std::thread::spawn(move || engine::kill_tree(pid));
        }
        self.dl.stage = "Cancelling".into();
        self.push_log("Cancel requested...".into());
    }

    pub fn install_tool(&mut self, which: Tool) {
        if self.installing.is_some() {
            return;
        }
        self.installing = Some(Installing { which, frac: 0.0, text: "Starting...".into() });
        self.spawn(move |tx, ctx| {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let mut progress = move |frac: f32, text: String| {
                let _ = progress_tx.send(Msg::ToolProgress { frac, text });
                progress_ctx.request_repaint();
            };
            let result = match which {
                Tool::Ytdlp => tools::install_ytdlp(&mut progress),
                Tool::Ffmpeg => tools::install_ffmpeg(&mut progress).map(|_| "FFmpeg ready".to_string()),
            };
            let _ = tx.send(Msg::ToolDone { which, result });
            ctx.request_repaint();
        });
    }

    pub fn install_everything(&mut self) {
        self.install_queue.clear();
        if self.tools.ytdlp.is_none() {
            self.install_queue.push(Tool::Ytdlp);
        }
        if !self.tools.ffmpeg.ready {
            self.install_queue.push(Tool::Ffmpeg);
        }
        if let Some(first) = self.install_queue.first().copied() {
            self.install_queue.remove(0);
            self.install_tool(first);
        }
    }

    fn add_history(&mut self, status: &str, output: &str) {
        let title = self.analysis.as_ref().map(|a| a.title.clone()).unwrap_or_else(|| self.filename.clone());
        let selected = format!("{} / {}", self.mode, self.format);
        self.history.insert(0, HistoryItem::now(&title, self.url.trim(), &selected, output, status));
        self.history.truncate(200);
        settings::save_history(&self.history);
    }

    // ------------------------------------------------------------ message pump

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Log(l) => self.push_log(l),
                Msg::Fonts(list) => {
                    for (name, bytes) in list {
                        self.fonts.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
                        for family in [FontFamily::Proportional, FontFamily::Name("bold".into())] {
                            if let Some(list) = self.fonts.families.get_mut(&family) {
                                list.push(name.clone());
                            }
                        }
                    }
                    self.ctx.set_fonts(self.fonts.clone());
                }
                Msg::Tools(status) => {
                    self.tools = status;
                    self.tools_loaded = true;
                }
                Msg::AppUpdate(result) => {
                    self.checking_update = false;
                    match result {
                        Ok(info) => {
                            self.app_update = Some(info);
                            self.app_update_error = None;
                        }
                        Err(e) => self.app_update_error = Some(e),
                    }
                }
                Msg::YtLatest(result) => match result {
                    Ok(v) => {
                        self.ytdlp_latest = Some(v);
                        self.ytdlp_check_error = None;
                        // Only the app's own copy is updated automatically; a yt-dlp from PATH is left alone.
                        let managed = self.tools.ytdlp.as_ref().map(|p| p.starts_with(settings::app_data_dir())).unwrap_or(false);
                        if self.settings.auto_update_ytdlp && managed && self.ytdlp_outdated() && self.installing.is_none() && !self.dl.running && !self.analyzing {
                            self.toast("Updating yt-dlp in the background", ToastKind::Info);
                            self.install_tool(Tool::Ytdlp);
                        }
                    }
                    Err(e) => self.ytdlp_check_error = Some(e),
                },
                Msg::Analysis { url, result } => {
                    self.analyzing = false;
                    match result {
                        Ok(a) => {
                            self.filename = format!("{}.{}", a.safe_filename, self.format);
                            self.analysis_url = url;
                            self.analysis_since = Instant::now();
                            self.analysis = Some(a);
                        }
                        Err(e) => {
                            self.push_log(format!("Analysis failed: {e}"));
                            let (summary, guidance) = engine::describe_analysis_error(&e);
                            self.analysis_error = Some((summary.to_string(), guidance.to_string(), e));
                            self.toast(summary, ToastKind::Error);
                        }
                    }
                }
                Msg::Thumb(img) => {
                    self.thumb = Some(self.ctx.load_texture("thumb", img, egui::TextureOptions::LINEAR));
                }
                Msg::ToolProgress { frac, text } => {
                    if let Some(i) = self.installing.as_mut() {
                        i.frac = frac;
                        i.text = text;
                    }
                }
                Msg::ToolDone { which, result } => {
                    self.installing = None;
                    match result {
                        Ok(info) => {
                            if which == Tool::Ffmpeg {
                                self.settings.ffmpeg_mode = "managed".into();
                            }
                            self.toast(
                                match which {
                                    Tool::Ytdlp => format!("yt-dlp ready ({info})"),
                                    Tool::Ffmpeg => "FFmpeg ready".to_string(),
                                },
                                ToastKind::Good,
                            );
                            let (mode, custom) = (self.settings.ffmpeg_mode.clone(), self.settings.custom_ffmpeg_path.clone());
                            self.spawn(move |tx, ctx| {
                                let _ = tx.send(Msg::Tools(tools::probe_all(&mode, &custom)));
                                let _ = tx.send(Msg::YtLatest(tools::latest_ytdlp_version()));
                                ctx.request_repaint();
                            });
                            if !self.install_queue.is_empty() {
                                let next = self.install_queue.remove(0);
                                self.install_tool(next);
                            }
                        }
                        Err(e) => {
                            self.install_queue.clear();
                            self.toast(e, ToastKind::Error);
                        }
                    }
                }
                Msg::Dl(event) => self.on_download_event(event),
                Msg::AppUpdateProgress { frac, text } => self.app_updating = Some((frac, text)),
                Msg::AppUpdateFailed(e) => {
                    self.app_updating = None;
                    self.toast(e, ToastKind::Error);
                }
                Msg::Browser(ev) => match ev {
                    BrowserEvent::Page { url, loading } => {
                        self.web_loading = loading;
                        if !url.is_empty() && url != "about:blank" {
                            self.web_address = url;
                        }
                    }
                    BrowserEvent::Download(name) => self.toast(format!("Browser download started: {name}"), ToastKind::Info),
                    BrowserEvent::OpenHere(url) => {
                        if let Some(b) = &self.browser {
                            self.web_address = b.navigate(&url);
                        }
                    }
                    BrowserEvent::SendToDownload(url) => self.send_to_download(url),
                },
            }
        }
    }

    fn on_download_event(&mut self, event: Event) {
        match event {
            Event::Log(l) => self.push_log(l),
            Event::Progress { percent, speed, eta, stage, detail } => {
                self.dl.percent = percent;
                self.dl.speed = speed;
                self.dl.eta = eta;
                self.dl.stage = stage;
                self.dl.detail = detail;
            }
            Event::Done(path) => {
                self.dl.running = false;
                self.dl.percent = 100.0;
                self.dl.finished = Some(Instant::now());
                self.dl.stage = "Complete".into();
                self.burst_at = Some(Instant::now());
                let shown = path.to_string_lossy().into_owned();
                self.add_history("success", &shown);
                self.toast("Download complete", ToastKind::Good);
                if self.settings.open_folder_after_download {
                    tools::reveal(&shown);
                }
                self.dl.done = Some(path);
            }
            Event::Failed(e) => {
                self.dl.running = false;
                self.dl.finished = Some(Instant::now());
                self.add_history("failed", self.folder.clone().as_str());
                self.push_log(format!("Failed: {e}"));
                self.dl.error = Some(e.clone());
                self.toast(e, ToastKind::Error);
            }
            Event::Cancelled => {
                self.dl.running = false;
                self.dl = DlState::default();
                self.toast("Download cancelled", ToastKind::Info);
            }
        }
    }

    pub fn send_to_download(&mut self, url: String) {
        if !browser::is_youtube(&url) {
            self.toast("Open a YouTube or YouTube Music page first.", ToastKind::Error);
            return;
        }
        self.url = url;
        self.tab = Tab::Download;
        self.focus_url = true;
        self.toast("Link copied from Web. Ready to analyze.", ToastKind::Good);
    }

    /// Checks GitHub, then downloads and launches the newest installer and quits so it can replace files.
    pub fn start_app_update(&mut self) {
        if self.app_updating.is_some() {
            return;
        }
        if self.dl.running {
            self.toast("Finish or cancel the active download before updating the app.", ToastKind::Error);
            return;
        }
        if self.installing.is_some() {
            self.toast("Wait for the current component update to finish first.", ToastKind::Error);
            return;
        }
        self.app_updating = Some((0.0, "Checking GitHub for updates...".into()));
        self.spawn(|tx, ctx| {
            let result = update::check(VERSION).and_then(|info| {
                if !info.available {
                    return Err(format!("The app is up to date ({VERSION})."));
                }
                let (ptx, pctx) = (tx.clone(), ctx.clone());
                let mut progress = move |frac: f32, text: String| {
                    let _ = ptx.send(Msg::AppUpdateProgress { frac, text: format!("Downloading version {}...  {text}", info_version_hint()) });
                    pctx.request_repaint();
                };
                update::download_and_launch(&info, &mut progress)
            });
            match result {
                Ok(()) => {
                    // The installer waits for this process to exit before replacing files.
                    std::thread::sleep(Duration::from_millis(600));
                    std::process::exit(0);
                }
                Err(e) => {
                    let _ = tx.send(Msg::AppUpdateFailed(e));
                    ctx.request_repaint();
                }
            }
        });
    }

    pub fn choose_folder(&mut self) {
        let start = PathBuf::from(&self.folder);
        let mut dialog = rfd::FileDialog::new().set_title("Choose the output folder");
        if start.is_dir() {
            dialog = dialog.set_directory(start);
        }
        if let Some(path) = dialog.pick_folder() {
            self.folder = path.to_string_lossy().into_owned();
            self.settings.default_output_folder = self.folder.clone();
        }
    }

    pub fn set_mode(&mut self, mode: &str) {
        if self.mode == mode {
            return;
        }
        let was_audio = self.mode == "audio";
        self.mode = mode.to_string();
        let is_audio = mode == "audio";
        if was_audio != is_audio {
            self.format = if is_audio {
                if settings::AUDIO_FORMATS.contains(&self.settings.default_format.as_str()) { self.settings.default_format.clone() } else { "mp3".into() }
            } else if settings::VIDEO_FORMATS.contains(&self.settings.default_format.as_str()) {
                self.settings.default_format.clone()
            } else {
                "mp4".into()
            };
            self.sync_filename_extension();
        }
        self.settings.default_mode = mode.to_string();
    }

    /// Keep the extension in the file name box in step with the chosen format.
    pub fn sync_filename_extension(&mut self) {
        let all: Vec<&str> = settings::AUDIO_FORMATS.iter().chain(settings::VIDEO_FORMATS.iter()).copied().collect();
        let stem = match self.filename.rsplit_once('.') {
            Some((s, ext)) if all.contains(&ext.to_lowercase().as_str()) => s.to_string(),
            _ => self.filename.clone(),
        };
        if !stem.is_empty() {
            self.filename = format!("{stem}.{}", self.format);
        }
    }

    fn save_if_changed(&mut self) {
        if self.demo {
            return;
        }
        if self.settings != self.saved {
            let ffmpeg_changed = self.settings.ffmpeg_mode != self.saved.ffmpeg_mode || self.settings.custom_ffmpeg_path != self.saved.custom_ffmpeg_path;
            settings::save_settings(&self.settings);
            self.saved = self.settings.clone();
            if ffmpeg_changed {
                self.refresh_tools();
            }
        }
    }

    /// Debug only: MXC_SHOT=<file.png> saves the app's own frame after MXC_SHOT_AT seconds, then exits.
    #[cfg(debug_assertions)]
    fn demo_screenshot(&mut self, ctx: &egui::Context) {
        let Ok(path) = std::env::var("MXC_SHOT") else { return };
        let at: f32 = std::env::var("MXC_SHOT_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
        if self.born.elapsed().as_secs_f32() > at && !self.shot_requested {
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, rgba) {
                    let _ = buf.save(&path);
                }
                std::process::exit(0);
            })));
        }
        ctx.request_repaint();
    }

    #[cfg(debug_assertions)]
    fn apply_demo(&mut self) {
        let Ok(kind) = std::env::var("MXC_DEMO") else { return };
        self.demo = true;
        self.settings.first_run_confirmed = true;
        if std::env::var("MXC_SPLASH").is_err() {
            self.settings.show_start_screen = false;
        }
        if let Ok(accent) = std::env::var("MXC_ACCENT") {
            self.settings.accent_color = accent;
        }
        self.tab = match std::env::var("MXC_TAB").as_deref() {
            Ok("history") => Tab::History,
            Ok("web") => Tab::Web,
            Ok("about") => Tab::About,
            Ok("settings") => Tab::Settings,
            _ => Tab::Download,
        };
        self.last_tab = self.tab;
        self.url = "https://example.com/watch?v=demo".into();
        self.focus_url = false;
        if kind == "empty" {
            return;
        }
        self.analysis = Some(Analysis {
            title: "Midnight Drive (Extended Mix)".into(),
            uploader: "Neon Atlas".into(),
            duration_text: "6:42".into(),
            duration_seconds: 402.0,
            safe_filename: "Midnight Drive (Extended Mix)".into(),
            audio_kbps: 160.0,
            audio_codec: "opus".into(),
            video_height: 1080,
            video_fps: 60.0,
            video_codec: "av01".into(),
            formats_count: 41,
            ..Default::default()
        });
        self.analysis_url = self.url.clone();
        self.filename = "Midnight Drive (Extended Mix).mp3".into();
        self.legal = true;
        let (w, h) = (320usize, 180usize);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (fx_, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                let glow = (1.0 - ((fx_ - 0.7).powi(2) + (fy - 0.35).powi(2)).sqrt() * 2.2).max(0.0);
                px.push(Color32::from_rgb((20.0 + 200.0 * glow) as u8, (16.0 + 70.0 * glow + 30.0 * fy) as u8, (50.0 + 120.0 * (1.0 - fy)) as u8));
            }
        }
        self.thumb = Some(self.ctx.load_texture("thumb", egui::ColorImage { size: [w, h], source_size: Vec2::new(w as f32, h as f32), pixels: px }, egui::TextureOptions::LINEAR));
        match kind.as_str() {
            "progress" => {
                self.dl = DlState { running: true, percent: 63.0, speed: "4.8 MB/s".into(), eta: "0:07".into(), stage: "Downloading audio".into(), detail: "9.4 MB / 14.9 MB".into(), started: Some(Instant::now()), ..Default::default() };
            }
            "done" => {
                self.dl = DlState { percent: 100.0, stage: "Complete".into(), done: Some(PathBuf::from("C:/Users/demo/Downloads/Midnight Drive (Extended Mix).mp3")), finished: Some(Instant::now() - Duration::from_secs(5)), ..Default::default() };
            }
            "failed" => {
                self.dl = DlState { percent: 40.0, error: Some("HTTP Error 403: Forbidden".into()), finished: Some(Instant::now()), ..Default::default() };
            }
            _ => {}
        }
        self.toast("Download complete", ToastKind::Good);
    }

    pub fn missing_tools(&self) -> bool {
        self.tools_loaded && (self.tools.ytdlp.is_none() || !self.tools.ffmpeg.ready)
    }

    pub fn ytdlp_outdated(&self) -> bool {
        match (&self.ytdlp_latest, self.tools.ytdlp.is_some()) {
            (Some(latest), true) => !self.tools.ytdlp_version.is_empty() && latest.trim() != self.tools.ytdlp_version.trim(),
            _ => false,
        }
    }
}

fn info_version_hint() -> &'static str {
    "update"
}

// ------------------------------------------------------------------ frame

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll();
        let motion = self.settings.motion_enabled;
        self.t = if motion { ctx.input(|i| i.time) as f32 } else { 0.0 };
        self.pal = Pal::new(&self.settings.accent_color, self.t, self.settings.rainbow_accent && motion);
        let pal = self.pal;

        if self.tab != self.last_tab {
            self.last_tab = self.tab;
            self.tab_since = Instant::now();
        }
        let tab_k = fx::ease_out(self.tab_since.elapsed().as_secs_f32() / 0.16);
        if tab_k < 1.0 {
            ctx.request_repaint();
        }
        // Animations need frames; idle is throttled so the app stays light on the GPU.
        let busy = self.dl.running || self.analyzing || self.installing.is_some() || self.burst_at.is_some();
        ctx.request_repaint_after(Duration::from_millis(if !motion {
            400
        } else if busy {
            16
        } else {
            16
        }));

        self.handle_shortcuts(&ctx);

        // Background: deep colour with drifting aurora clouds.
        let screen = ui.max_rect();
        ui.painter().rect_filled(screen, 0, fx::BG);
        fx::aurora(ui.painter(), screen, self.t, pal, if self.dl.running { 0.6 } else { 0.4 });

        egui::Panel::left("nav")
            .exact_size(236.0)
            .frame(Frame::new().fill(Color32::from_rgba_unmultiplied(22, 23, 26, 215)).inner_margin(Margin::same(16)).stroke(Stroke::new(1.0, fx::BORDER)))
            .show_inside(ui, |ui| self.sidebar(ui));

        self.web_rect = None;
        egui::CentralPanel::default().frame(Frame::new().inner_margin(Margin::symmetric(30, 24))).show_inside(ui, |ui| {
            if self.tab == Tab::Web {
                ui.set_opacity(tab_k);
                self.web_rect = self.web_page(ui);
                return;
            }
            egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_opacity(tab_k);
                ui.add_space((1.0 - tab_k) * 16.0);
                let avail = ui.available_width();
                let w = avail.min(940.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(((avail - w) / 2.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        match self.tab {
                            Tab::Download => self.download_page(ui),
                            Tab::Web => {}
                            Tab::About => self.about_page(ui),
                            Tab::History => self.history_page(ui),
                            Tab::Settings => self.settings_page(ui),
                        }
                        ui.add_space(24.0);
                    });
                });
            });
        });

        self.drive_browser(frame, &ctx);
        #[cfg(debug_assertions)]
        self.demo_screenshot(&ctx);
        self.legal_modal(&ctx);
        self.draw_burst(&ctx);
        self.draw_toasts(&ctx);
        self.draw_splash(&ctx);
        self.save_if_changed();
    }
}

impl App {
    /// Creates the web view on first use and keeps it glued to the Web tab area.
    fn drive_browser(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        if self.want_browser && self.browser.is_none() && self.browser_error.is_none() && self.tab == Tab::Web {
            self.want_browser = false;
            let start = self.pending_url.take().map(|u| browser::normalize_url(&u)).unwrap_or_else(|| browser::normalize_url(&self.web_address));
            match Browser::create(frame, &start, ctx, self.tx.clone()) {
                Ok(b) => {
                    self.web_address = start;
                    self.web_loading = true;
                    self.browser = Some(b);
                }
                Err(e) => self.browser_error = Some(e),
            }
        }
        let overlay = !self.settings.first_run_confirmed || self.born.elapsed().as_secs_f32() < self.splash_len();
        let rect = if self.tab == Tab::Web && !overlay { self.web_rect } else { None };
        let ppp = ctx.pixels_per_point();
        if let Some(b) = self.browser.as_mut() {
            b.place(rect, ppp);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (ctrl_l, ctrl_o, ctrl_enter, esc) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::L),
                i.modifiers.command && i.key_pressed(egui::Key::O),
                i.modifiers.command && i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if !self.settings.first_run_confirmed {
            return;
        }
        if ctrl_l {
            if self.tab == Tab::Web {
                self.focus_web_address = true;
            } else {
                self.tab = Tab::Download;
                self.focus_url = true;
            }
        }
        if ctrl_o {
            self.choose_folder();
        }
        if ctrl_enter {
            if self.analysis.is_some() && self.analysis_url == self.url.trim() { self.start_download() } else { self.start_analyze() }
        }
        if esc {
            self.cancel_download();
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal;
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            fx::logo(ui.painter(), rect.center(), 44.0, pal, self.t, 0.0);
            ui.vertical(|ui| {
                ui.add_space(3.0);
                ui.label(fx::heading("MusicXCST", 18.0, fx::TEXT));
                ui.label(RichText::new("Downloader").size(12.5).color(fx::MUTED));
            });
        });
        ui.add_space(28.0);
        fx::label_small(ui, "Workspace");
        ui.add_space(6.0);

        let items = [
            (Tab::Download, "Download", Icon::Download),
            (Tab::Web, "Web", Icon::Globe),
            (Tab::History, "History", Icon::History),
            (Tab::Settings, "Settings", Icon::Settings),
            (Tab::About, "About", Icon::Info),
        ];
        let item_h = 44.0;
        let gap = 4.0;
        let top = ui.cursor().top();
        let width = ui.available_width();
        let left = ui.cursor().left();
        let selected = items.iter().position(|i| i.0 == self.tab).unwrap_or(0) as f32;
        // Two spring-driven edges: the leading edge races ahead and the trailing edge lags,
        // so the highlight stretches like a drop of liquid and then snaps back.
        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
        let target_top = selected * (item_h + gap);
        let target_bot = target_top + item_h;
        let down = target_bot > self.nav[1] + 0.5;
        let up = target_top < self.nav[0] - 0.5;
        let (k_top, k_bot) = if down { (260.0, 1100.0) } else if up { (1100.0, 260.0) } else { (700.0, 700.0) };
        let mut moving = false;
        for (i, (target, k)) in [(target_top, k_top), (target_bot, k_bot)].into_iter().enumerate() {
            let c = 2.0 * (k as f32).sqrt() * 0.72;
            let x = self.nav[i];
            let v = self.nav[2 + i];
            let v = v + (k * (target - x) - c * v) * dt;
            let x = x + v * dt;
            self.nav[i] = x;
            self.nav[2 + i] = v;
            if (target - x).abs() > 0.05 || v.abs() > 0.5 {
                moving = true;
            }
        }
        if moving {
            ui.ctx().request_repaint();
        } else {
            self.nav[0] = target_top;
            self.nav[1] = target_bot;
        }
        let (a_top, a_bot) = (self.nav[0].min(self.nav[1] - 20.0), self.nav[1]);
        let stretch = ((a_bot - a_top) / item_h - 1.0).clamp(0.0, 1.5);
        let pinch = stretch * 5.0;
        let pos = ((a_top + a_bot) / 2.0 - item_h / 2.0) / (item_h + gap);
        let ind = Rect::from_min_max(Pos2::new(left + pinch, top + a_top), Pos2::new(left + width - pinch, top + a_bot));
        let p = ui.painter();
        fx::glow(p, ind.center(), width * 0.55, fx::alpha(pal.a, 0.10));
        p.rect_filled(ind, CornerRadius::same(12), fx::alpha(pal.a, 0.13));
        p.rect_stroke(ind, CornerRadius::same(12), Stroke::new(1.0, fx::alpha(pal.a, 0.35)), StrokeKind::Inside);
        let bar = Rect::from_center_size(Pos2::new(ind.left() + 2.0, ind.center().y), Vec2::new(3.5, 20.0 + stretch * 14.0));
        fx::gradient_pill(p, bar, pal.a, pal.b);

        for (i, (tab, label, icon)) in items.iter().enumerate() {
            let rect = Rect::from_min_size(Pos2::new(left, top + i as f32 * (item_h + gap)), Vec2::new(width, item_h));
            let resp = ui.interact(rect, Id::new(("nav", i)), Sense::click());
            let hov = ui.ctx().animate_bool_with_time(Id::new(("navh", i)), resp.hovered(), 0.14);
            let lit = (1.0 - (pos - i as f32).abs()).clamp(0.0, 1.0);
            let col = fx::mix(fx::mix(fx::MUTED, fx::TEXT, hov), pal.a, lit);
            fx::icon(ui.painter(), *icon, Pos2::new(rect.left() + 28.0 + 2.0 * hov, rect.center().y), 8.5, col);
            ui.painter().text(Pos2::new(rect.left() + 52.0 + 2.0 * hov, rect.center().y), Align2::LEFT_CENTER, *label, if lit > 0.5 { fx::bold(15.0) } else { egui::FontId::proportional(15.0) }, col);
            if *tab == Tab::History && !self.history.is_empty() {
                ui.painter().text(Pos2::new(rect.right() - 14.0, rect.center().y), Align2::RIGHT_CENTER, self.history.len().to_string(), egui::FontId::proportional(12.0), fx::DIM);
            }
            if *tab == Tab::Settings && (self.app_update.as_ref().map(|u| u.available).unwrap_or(false) || self.ytdlp_outdated()) {
                ui.painter().circle_filled(Pos2::new(rect.right() - 16.0, rect.center().y), 4.0, fx::WARN);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.tab = *tab;
            }
        }
        ui.allocate_space(Vec2::new(width, items.len() as f32 * (item_h + gap)));

        let remaining = ui.available_height();
        ui.add_space((remaining - 150.0).max(8.0));
        Frame::new().fill(fx::CARD).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).stroke(Stroke::new(1.0, fx::BORDER)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let engine_ok = self.tools.ytdlp.is_some();
            let ffmpeg_ok = self.tools.ffmpeg.ready;
            for (label, ok, detail) in [
                ("yt-dlp", engine_ok, if engine_ok { self.tools.ytdlp_version.clone() } else { "missing".to_string() }),
                ("FFmpeg", ffmpeg_ok, if ffmpeg_ok { "ready".to_string() } else { "missing".to_string() }),
                ("JS runtime", self.tools.js.is_some(), self.tools.js.clone().unwrap_or_else(|| "optional".into())),
            ] {
                ui.horizontal(|ui| {
                    let c = if !self.tools_loaded { fx::DIM } else if ok { fx::GOOD } else if label == "JS runtime" { fx::DIM } else { fx::BAD };
                    fx::dot(ui, c, !self.tools_loaded);
                    ui.label(RichText::new(label).size(12.5).color(fx::TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(detail).size(11.5).color(fx::DIM));
                    });
                });
            }
            ui.add_space(2.0);
            ui.label(RichText::new(format!("v{VERSION}  ·  Rust")).size(11.5).color(fx::DIM));
        });
    }

    fn legal_modal(&mut self, ctx: &egui::Context) {
        if self.settings.first_run_confirmed {
            return;
        }
        let pal = self.pal;
        let screen = ctx.content_rect();
        ctx.layer_painter(LayerId::new(Order::Middle, Id::new("dim"))).rect_filled(screen, 0, Color32::from_black_alpha(190));
        let k = fx::ease_out((self.born.elapsed().as_secs_f32() - self.splash_len()).max(0.0) / 0.4);
        let mut accepted = false;
        egui::Area::new(Id::new("legal")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, (1.0 - k) * 20.0]).show(ctx, |ui| {
            ui.set_opacity(k);
            Frame::new().fill(fx::CARD).corner_radius(CornerRadius::same(18)).inner_margin(Margin::same(28)).stroke(Stroke::new(1.0, fx::alpha(pal.a, 0.4))).show(ui, |ui| {
                ui.set_width(460.0);
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    fx::logo(ui.painter(), rect.center(), 64.0, pal, self.t, 1.0);
                    ui.add_space(10.0);
                    ui.label(fx::heading("Before you start", 22.0, fx::TEXT));
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Use this tool only for music, audio, or video you own, have permission to use, or are legally allowed to download. You alone are responsible for what you download; B1progame and MusicXCST Downloader are not responsible for downloads of content you do not own or have rights to use.").size(14.0).color(fx::MUTED));
                ui.add_space(8.0);
                ui.label(RichText::new("The app does not bypass DRM, paywalls, logins, private content, age restrictions or geo-blocks, and it has no telemetry.").size(13.0).color(fx::DIM));
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    if fx::primary_button(ui, pal, "I Understand", true, Vec2::new(220.0, 46.0), self.settings.motion_enabled).clicked() {
                        accepted = true;
                    }
                });
            });
        });
        if accepted {
            self.settings.first_run_confirmed = true;
        }
    }

    fn draw_burst(&mut self, ctx: &egui::Context) {
        let Some(at) = self.burst_at else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 1.8 || !self.settings.motion_enabled {
            self.burst_at = None;
            return;
        }
        if let Some(center) = self.ring_center {
            fx::burst(&ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("burst"))), center, age, self.pal);
        }
        ctx.request_repaint();
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.born.elapsed().as_secs_f32() < 4.6);
        if self.toasts.is_empty() {
            return;
        }
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("toasts")));
        let screen = ctx.content_rect();
        let mut y = screen.top() + 18.0;
        for toast in &self.toasts {
            let age = toast.born.elapsed().as_secs_f32();
            let slide = fx::ease_out_back((age / 0.35).min(1.0));
            let fade = (1.0 - ((age - 4.1) / 0.5).clamp(0.0, 1.0)).min(1.0);
            let color = match toast.kind {
                ToastKind::Info => self.pal.a,
                ToastKind::Good => fx::GOOD,
                ToastKind::Error => fx::BAD,
            };
            let galley = painter.layout(toast.text.clone(), egui::FontId::proportional(14.0), fx::TEXT, 340.0);
            let size = Vec2::new(galley.size().x + 52.0, galley.size().y + 24.0);
            let x = screen.right() - 20.0 - size.x + (1.0 - slide) * (size.x + 30.0);
            let rect = Rect::from_min_size(Pos2::new(x, y), size);
            painter.rect_filled(rect.expand(1.0), CornerRadius::same(13), fx::alpha(Color32::BLACK, 0.45 * fade));
            painter.rect_filled(rect, CornerRadius::same(12), fx::alpha(Color32::from_rgb(36, 37, 42), fade));
            painter.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, fx::alpha(color, 0.55 * fade)), StrokeKind::Inside);
            painter.circle_filled(Pos2::new(rect.left() + 18.0, rect.center().y), 4.0, fx::alpha(color, fade));
            painter.galley(Pos2::new(rect.left() + 34.0, rect.top() + 12.0), galley, fx::alpha(fx::TEXT, fade));
            // Time-left hairline along the bottom edge.
            let left = (1.0 - age / 4.6).clamp(0.0, 1.0);
            painter.line_segment(
                [Pos2::new(rect.left() + 12.0, rect.bottom() - 1.5), Pos2::new(rect.left() + 12.0 + (rect.width() - 24.0) * left, rect.bottom() - 1.5)],
                Stroke::new(1.5, fx::alpha(color, 0.6 * fade)),
            );
            y += size.y + 10.0;
        }
        ctx.request_repaint();
    }

    fn splash_len(&self) -> f32 {
        if self.settings.show_start_screen && self.settings.motion_enabled { SPLASH_SECONDS } else { 0.0 }
    }

    fn draw_splash(&self, ctx: &egui::Context) {
        let len = self.splash_len();
        let age = self.born.elapsed().as_secs_f32();
        if len <= 0.0 || age >= len {
            return;
        }
        ctx.request_repaint();
        let pal = self.pal;
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::new("splash")));
        let fade_out = 1.0 - fx::ease_in_out((age - (len - 0.55)) / 0.55);
        p.rect_filled(screen, 0, fx::alpha(fx::BG, fade_out));
        let c = screen.center();
        let t = age;
        fx::aurora(&p, screen, t * 1.6, pal, 1.8 * fade_out);
        let logo_c = c + Vec2::new(0.0, -34.0);
        // Equalizer skyline rising from the bottom edge, calm at first and lively at the end.
        let sky = Rect::from_min_max(Pos2::new(screen.left(), screen.bottom() - 150.0), Pos2::new(screen.right(), screen.bottom()));
        let rise = fx::ease_out(((t - 0.2) / 1.2).clamp(0.0, 1.0));
        fx::equalizer(&p.with_clip_rect(screen), Rect::from_min_size(sky.min, Vec2::new(sky.width(), sky.height() * rise)), t * 2.2, 0.25 + 0.55 * rise, pal, ((screen.width() / 14.0) as usize).clamp(20, 120));

        // Impact flash and shock rings when the mark lands.
        let flash = (1.0 - ((t - 0.55) / 0.5).clamp(0.0, 1.0)) * ((t - 0.35) / 0.2).clamp(0.0, 1.0);
        if flash > 0.0 {
            fx::glow(&p, logo_c, 260.0, fx::alpha(Color32::WHITE, 0.35 * flash * fade_out));
        }
        for i in 0..3 {
            let k = ((t - 0.55 - i as f32 * 0.22) / 1.0).clamp(0.0, 1.0);
            if k > 0.0 && k < 1.0 {
                p.circle_stroke(logo_c, 70.0 + 300.0 * fx::ease_out(k), Stroke::new(2.0 - k, fx::alpha(pal.at(i as f32 / 2.0), (1.0 - k) * 0.55 * fade_out)));
            }
        }

        // The mark drops in with a bounce and slight tilt-free overshoot.
        let drop_k = (t / 0.7).min(1.0);
        let scale = fx::ease_out_back(drop_k);
        let y_off = (1.0 - fx::ease_out(drop_k)) * -90.0;
        fx::logo(&p, logo_c + Vec2::new(0.0, y_off), 112.0 * scale.max(0.01), pal, t, scale.min(1.0) * fade_out);

        // Gradient ring that draws itself around the mark.
        let ring_k = fx::ease_in_out(((t - 0.5) / 1.0).clamp(0.0, 1.0));
        if ring_k > 0.0 {
            fx::ring(&p, logo_c, 84.0, 3.0, ring_k, Pal { a: fx::alpha(pal.a, fade_out), b: fx::alpha(pal.b, fade_out) }, fx::alpha(fx::BORDER, 0.5 * fade_out), false);
        }

        // Letters of the name slide up, then a light sweeps across them.
        let name = "MusicXCST";
        let font = fx::bold(40.0);
        let total_w: f32 = name.chars().map(|ch| p.layout_no_wrap(ch.to_string(), font.clone(), fx::TEXT).size().x).sum();
        let mut x = c.x - total_w / 2.0;
        let sweep = ((t - 1.2) / 0.8).clamp(0.0, 1.0);
        for (i, ch) in name.chars().enumerate() {
            let k = fx::ease_out(((t - 0.75 - i as f32 * 0.04) / 0.35).clamp(0.0, 1.0));
            let g = p.layout_no_wrap(ch.to_string(), font.clone(), Color32::WHITE);
            let w = g.size().x;
            let pos = (i as f32 + 0.5) / name.chars().count() as f32;
            let lit = (1.0 - ((pos - sweep * 1.4 + 0.2).abs() * 5.0)).clamp(0.0, 1.0);
            let base = if i >= 5 { fx::mix(fx::TEXT, pal.a, 0.85) } else { fx::TEXT };
            let color = fx::mix(base, pal.a, lit * 0.8);
            p.galley_with_override_text_color(Pos2::new(x, c.y + 44.0 + (1.0 - k) * 22.0), g, fx::alpha(color, k * fade_out));
            x += w;
        }
        let sub = fx::ease_out(((t - 1.15) / 0.5).clamp(0.0, 1.0));
        p.text(Pos2::new(c.x, c.y + 108.0), Align2::CENTER_CENTER, "D O W N L O A D E R   ·   N O W   I N   R U S T", fx::bold(11.5), fx::alpha(fx::MUTED, sub * fade_out));

        // Loading hairline.
        let bar_w = 220.0;
        let bar = Rect::from_center_size(Pos2::new(c.x, c.y + 140.0), Vec2::new(bar_w, 3.0));
        p.rect_filled(bar, CornerRadius::same(2), fx::alpha(fx::BORDER, fade_out));
        let prog = fx::ease_in_out((t / (len - 0.35)).clamp(0.0, 1.0));
        let fillr = Rect::from_min_size(bar.min, Vec2::new((bar_w * prog).max(3.0), 3.0));
        fx::gradient_pill(&p, fillr, fx::alpha(pal.a, fade_out), fx::alpha(pal.b, fade_out));
        fx::glow(&p, Pos2::new(fillr.right(), bar.center().y), 22.0, fx::alpha(pal.b, 0.6 * fade_out));
    }
}

// ------------------------------------------------------------------ setup helpers

fn fetch_thumbnail(url: &str) -> Option<egui::ColorImage> {
    let client = tools::http_client().ok()?;
    let bytes = client.get(url).timeout(Duration::from_secs(15)).send().ok()?.error_for_status().ok()?.bytes().ok()?;
    let img = image::load_from_memory(&bytes).ok()?;
    let img = img.thumbnail(640, 360).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

fn install_fonts(ctx: &egui::Context) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let root = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:/Windows")).join("Fonts");
    let mut bold_list: Vec<String> = Vec::new();
    if let Ok(bytes) = std::fs::read(root.join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
            list.insert(0, "segoe".into());
        }
        bold_list.push("segoe".into());
    }
    if let Ok(bytes) = std::fs::read(root.join("segoeuib.ttf")) {
        fonts.font_data.insert("segoe-bold".into(), Arc::new(FontData::from_owned(bytes)));
        bold_list.insert(0, "segoe-bold".into());
    }
    if let Some(defaults) = fonts.families.get(&FontFamily::Proportional) {
        for name in defaults {
            if !bold_list.contains(name) {
                bold_list.push(name.clone());
            }
        }
    }
    fonts.families.insert(FontFamily::Name("bold".into()), bold_list);
    ctx.set_fonts(fonts.clone());
    fonts
}

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = fx::BG;
    v.window_fill = fx::CARD;
    v.extreme_bg_color = fx::FIELD;
    v.faint_bg_color = fx::CARD;
    v.override_text_color = Some(fx::TEXT);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(86, 240, 255, 70);
    v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(86, 240, 255));
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(9);
    }
    v.widgets.inactive.bg_fill = fx::FIELD;
    v.widgets.inactive.weak_bg_fill = fx::FIELD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, fx::BORDER);
    v.widgets.hovered.bg_fill = fx::CARD_HI;
    v.widgets.hovered.weak_bg_fill = fx::CARD_HI;
    v.popup_shadow = egui::Shadow::NONE;
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(10.0, 9.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.scroll.bar_width = 6.0;
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.5));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Monospace, egui::FontId::monospace(12.5));
    });
}

/// Dark caption bar in the app's colours instead of the Windows accent colour (Windows 11).
#[cfg(windows)]
fn style_title_bar(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attribute: u32, value: *const std::ffi::c_void, size: u32) -> i32;
    }
    let Ok(handle) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = h.hwnd.get();
    let dark: u32 = 1;
    let caption: u32 = 0x001A_1716; // COLORREF 0x00BBGGRR for (22, 23, 26)
    let text: u32 = 0x00FA_F3F0;
    unsafe {
        DwmSetWindowAttribute(hwnd, 20, &dark as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, 34, &caption as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, 35, &caption as *const u32 as *const _, 4);
        DwmSetWindowAttribute(hwnd, 36, &text as *const u32 as *const _, 4);
    }
}
