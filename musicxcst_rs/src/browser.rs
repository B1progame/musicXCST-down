//! The built-in web browser (WebView2 through wry), shown as a child window inside the app.

use crate::settings::app_data_dir;
use eframe::egui;
use raw_window_handle::HasWindowHandle;
use std::sync::mpsc::Sender;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder};

pub const HOME: &str = "https://www.google.com/";

/// Text or a URL typed in the address bar becomes a real URL or a Google search.
pub fn normalize_url(value: &str) -> String {
    let text = value.trim();
    if text.is_empty() {
        return HOME.to_string();
    }
    let with_scheme = if text.contains("://") { text.to_string() } else { format!("https://{text}") };
    let rest = with_scheme.split_once("://").map(|(_, r)| r).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let looks_like_host = !host.is_empty() && !host.contains(' ') && (host.contains('.') || host.starts_with("localhost"));
    let scheme_ok = with_scheme.starts_with("http://") || with_scheme.starts_with("https://");
    if scheme_ok && looks_like_host && !text.contains(' ') {
        with_scheme
    } else {
        format!("https://www.google.com/search?q={}", url_encode(text))
    }
}

fn url_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn is_youtube(url: &str) -> bool {
    let host = url.split_once("://").map(|(_, r)| r).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("").to_lowercase();
    host == "youtube.com" || host.ends_with(".youtube.com") || host == "youtu.be"
}

#[derive(Debug)]
pub enum BrowserEvent {
    Page { url: String, loading: bool },
    Download(String),
    SendToDownload(String),
    OpenHere(String),
}

const INIT_SCRIPT: &str = r#"
(function () {
  var host = location.hostname;
  if (!(host === 'youtube.com' || host.endsWith('.youtube.com') || host === 'youtu.be')) return;
  document.documentElement.style.colorScheme = 'dark';
  function add() {
    if (!document.body || document.getElementById('musicxcst-send-download')) return;
    var b = document.createElement('button');
    b.id = 'musicxcst-send-download';
    b.setAttribute('aria-label', 'Send this page to MusicXCST Downloader');
    b.innerHTML = '<span style="font-size:18px">&#8595;</span><span>Download</span>';
    Object.assign(b.style, {
      position: 'fixed', top: '14px', right: '18px', zIndex: '2147483647', display: 'flex',
      alignItems: 'center', gap: '7px', padding: '10px 15px', border: '0', borderRadius: '10px',
      cursor: 'pointer', color: '#fff', background: 'linear-gradient(135deg,#ff6b5e,#ff2d55)',
      font: '700 14px Segoe UI, sans-serif', boxShadow: '0 10px 30px rgba(255,45,85,.35)'
    });
    b.onclick = function () { window.ipc.postMessage('download:' + location.href); };
    document.body.appendChild(b);
  }
  add();
  new MutationObserver(add).observe(document.documentElement, { childList: true, subtree: true });
})();
"#;

pub struct Browser {
    view: WebView,
    _context: Box<WebContext>,
    pub zoom: f64,
    last: Option<(i32, i32, u32, u32)>,
    visible: bool,
}

impl Browser {
    pub fn create<W: HasWindowHandle>(
        window: &W,
        start_url: &str,
        ctx: &egui::Context,
        send: Sender<crate::app::Msg>,
    ) -> Result<Self, String> {
        let mut context = Box::new(WebContext::new(Some(app_data_dir().join("browser"))));
        let (a, b, c, d) = (send.clone(), send.clone(), send.clone(), send);
        let (ra, rb, rc, rd) = (ctx.clone(), ctx.clone(), ctx.clone(), ctx.clone());
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(start_url)
            .with_visible(false)
            .with_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(10u32, 10u32).into() })
            .with_hotkeys_zoom(true)
            .with_clipboard(true)
            .with_initialization_script(INIT_SCRIPT)
            .with_ipc_handler(move |req| {
                if let Some(url) = req.body().strip_prefix("download:") {
                    let _ = a.send(crate::app::Msg::Browser(BrowserEvent::SendToDownload(url.to_string())));
                    ra.request_repaint();
                }
            })
            .with_on_page_load_handler(move |event, url| {
                let _ = b.send(crate::app::Msg::Browser(BrowserEvent::Page { url, loading: matches!(event, PageLoadEvent::Started) }));
                rb.request_repaint();
            })
            .with_new_window_req_handler(move |url, _| {
                let _ = c.send(crate::app::Msg::Browser(BrowserEvent::OpenHere(url)));
                rc.request_repaint();
                NewWindowResponse::Deny
            })
            .with_download_started_handler(move |url, path| {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(url);
                let _ = d.send(crate::app::Msg::Browser(BrowserEvent::Download(name)));
                rd.request_repaint();
                true
            })
            .build_as_child(window)
            .map_err(|e| e.to_string())?;
        Ok(Self { view, _context: context, zoom: 1.0, last: None, visible: false })
    }

    /// Place the native view over `rect` (in egui points) or hide it.
    pub fn place(&mut self, rect: Option<egui::Rect>, pixels_per_point: f32) {
        match rect {
            Some(r) if r.width() > 8.0 && r.height() > 8.0 => {
                let bounds = (
                    (r.left() * pixels_per_point).round() as i32,
                    (r.top() * pixels_per_point).round() as i32,
                    (r.width() * pixels_per_point).round() as u32,
                    (r.height() * pixels_per_point).round() as u32,
                );
                if self.last != Some(bounds) {
                    let _ = self.view.set_bounds(Rect {
                        position: PhysicalPosition::new(bounds.0, bounds.1).into(),
                        size: PhysicalSize::new(bounds.2, bounds.3).into(),
                    });
                    self.last = Some(bounds);
                }
                if !self.visible {
                    let _ = self.view.set_visible(true);
                    self.visible = true;
                }
            }
            _ => {
                if self.visible {
                    let _ = self.view.set_visible(false);
                    self.visible = false;
                }
            }
        }
    }

    pub fn navigate(&self, value: &str) -> String {
        let url = normalize_url(value);
        let _ = self.view.load_url(&url);
        url
    }

    pub fn back(&self) {
        let _ = self.view.evaluate_script("history.back()");
    }

    pub fn forward(&self) {
        let _ = self.view.evaluate_script("history.forward()");
    }

    pub fn reload(&self) {
        let _ = self.view.reload();
    }

    pub fn stop(&self) {
        let _ = self.view.evaluate_script("window.stop()");
    }

    pub fn find(&self, text: &str) {
        let quoted = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        let _ = self.view.evaluate_script(&format!("window.find({quoted})"));
    }

    pub fn zoom_by(&mut self, delta: f64) -> u32 {
        self.zoom = (self.zoom + delta).clamp(0.25, 3.0);
        let _ = self.view.zoom(self.zoom);
        (self.zoom * 100.0).round() as u32
    }

    pub fn current_url(&self) -> String {
        self.view.url().unwrap_or_default()
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_normalize() {
        assert_eq!(normalize_url(""), HOME);
        assert_eq!(normalize_url("youtube.com/watch?v=1"), "https://youtube.com/watch?v=1");
        assert_eq!(normalize_url("http://localhost:8080/x"), "http://localhost:8080/x");
        assert_eq!(normalize_url("lofi hip hop"), "https://www.google.com/search?q=lofi+hip+hop");
        assert_eq!(normalize_url("hello"), "https://www.google.com/search?q=hello");
    }

    #[test]
    fn youtube_hosts() {
        assert!(is_youtube("https://music.youtube.com/watch?v=x"));
        assert!(is_youtube("https://youtu.be/abc"));
        assert!(!is_youtube("https://notyoutube.com/"));
    }
}
