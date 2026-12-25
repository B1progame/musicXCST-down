//! Web tab, About page, and the extra detail blocks of the Download page.

use crate::app::{App, ToastKind, VERSION};
use crate::browser;
use crate::fx::{self, Icon, BORDER, DIM, FIELD, GOOD, MUTED, TEXT};
use crate::tools;
use eframe::egui::{self, Color32, CornerRadius, FontId, Frame, Id, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

impl App {
    // ============================================================ Web

    /// Toolbar in egui; the remaining space is returned so the native web view can sit on top.
    pub fn web_page(&mut self, ui: &mut Ui) -> Option<Rect> {
        let pal = self.pal;
        let mut go: Option<String> = None;
        let mut action = WebAction::None;

        ui.horizontal(|ui| {
            ui.label(fx::heading("Web", 26.0, TEXT));
            ui.add_space(8.0);
            let (state, color) = if self.browser_error.is_some() {
                ("Unavailable", fx::BAD)
            } else if self.browser.is_none() {
                ("Browser closed", DIM)
            } else if self.web_loading {
                ("Loading...", fx::WARN)
            } else {
                ("Ready", GOOD)
            };
            fx::badge(ui, state, color);
        });
        ui.add_space(8.0);

        Frame::new().fill(fx::CARD).corner_radius(CornerRadius::same(14)).inner_margin(Margin::symmetric(10, 8)).stroke(Stroke::new(1.0, BORDER)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if fx::icon_button(ui, pal, Icon::Back, "Back", false).clicked() {
                    action = WebAction::Back;
                }
                if fx::icon_button(ui, pal, Icon::Forward, "Forward", false).clicked() {
                    action = WebAction::Forward;
                }
                let reload_icon = if self.web_loading { Icon::Close } else { Icon::Retry };
                if fx::icon_button(ui, pal, reload_icon, if self.web_loading { "Stop" } else { "Reload (Ctrl+R)" }, false).clicked() {
                    action = if self.web_loading { WebAction::Stop } else { WebAction::Reload };
                }
                if fx::icon_button(ui, pal, Icon::Home, "Home", false).clicked() {
                    go = Some(browser::HOME.to_string());
                }
                let send_w = 132.0;
                let go_w = 44.0;
                let field_w = (ui.available_width() - send_w - go_w - ui.spacing().item_spacing.x * 2.0).max(120.0);
                let addr_id = Id::new("web_address");
                let focused = ui.memory(|m| m.has_focus(addr_id));
                ui.allocate_ui(Vec2::new(field_w, 34.0), |ui| {
                    fx::field(ui, pal, focused, |ui| {
                        ui.set_width(field_w - 30.0);
                        let edit = egui::TextEdit::singleline(&mut self.web_address)
                            .id(addr_id)
                            .hint_text("Search or type a web address")
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(14.0));
                        let r = ui.add(edit);
                        if self.focus_web_address {
                            r.request_focus();
                            self.focus_web_address = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            go = Some(self.web_address.clone());
                        }
                    });
                });
                if fx::icon_button(ui, pal, Icon::Search, "Go", false).clicked() {
                    go = Some(self.web_address.clone());
                }
                if fx::primary_button(ui, pal, "To Download", true, Vec2::new(send_w, 34.0), self.settings.motion_enabled).clicked() {
                    action = WebAction::SendToDownload;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if fx::chip(ui, pal, "YouTube", false).clicked() {
                    go = Some("https://www.youtube.com/".into());
                }
                if fx::chip(ui, pal, "YouTube Music", false).clicked() {
                    go = Some("https://music.youtube.com/".into());
                }
                if fx::chip(ui, pal, "Find", self.web_find_open).clicked() {
                    self.web_find_open = !self.web_find_open;
                }
                ui.add_space(6.0);
                if fx::icon_button(ui, pal, Icon::Minus, "Zoom out", false).clicked() {
                    action = WebAction::Zoom(-0.1);
                }
                ui.label(RichText::new(format!("{}%", self.web_zoom_pct)).size(12.5).color(MUTED));
                if fx::icon_button(ui, pal, Icon::Plus, "Zoom in", false).clicked() {
                    action = WebAction::Zoom(0.1);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if fx::ghost_button(ui, pal, "Open externally", Vec2::new(126.0, 28.0), true).clicked() {
                        action = WebAction::External;
                    }
                    if fx::ghost_button(ui, pal, "Copy address", Vec2::new(112.0, 28.0), true).clicked() {
                        action = WebAction::Copy;
                    }
                });
            });
            if self.web_find_open {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(&mut self.web_find).hint_text("Find on this page").desired_width(260.0);
                    let r = ui.add(edit);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (enter || fx::ghost_button(ui, pal, "Find next", Vec2::new(92.0, 28.0), !self.web_find.is_empty()).clicked()) && !self.web_find.is_empty() {
                        action = WebAction::Find(self.web_find.clone());
                    }
                });
            }
        });
        ui.add_space(10.0);

        if self.browser.is_none() && self.browser_error.is_none() {
            // created by the frame, which owns the window handle
            self.want_browser = true;
        }
        let first_go = go.take();
        if let Some(value) = first_go {
            if self.browser.is_none() {
                self.pending_url = Some(value);
                self.want_browser = true;
            } else if let Some(b) = &self.browser {
                self.web_address = b.navigate(&value);
                self.web_loading = true;
            }
        }
        match action {
            WebAction::None => {}
            WebAction::Back => self.browser.as_ref().map(|b| b.back()).unwrap_or(()),
            WebAction::Forward => self.browser.as_ref().map(|b| b.forward()).unwrap_or(()),
            WebAction::Reload => self.browser.as_ref().map(|b| b.reload()).unwrap_or(()),
            WebAction::Stop => {
                if let Some(b) = &self.browser {
                    b.stop();
                }
                self.web_loading = false;
            }
            WebAction::Zoom(d) => {
                if let Some(b) = self.browser.as_mut() {
                    self.web_zoom_pct = b.zoom_by(d);
                }
            }
            WebAction::Find(text) => self.browser.as_ref().map(|b| b.find(&text)).unwrap_or(()),
            WebAction::Copy => {
                let url = self.browser.as_ref().map(|b| b.current_url()).filter(|u| !u.is_empty()).unwrap_or_else(|| self.web_address.clone());
                ui.ctx().copy_text(url);
                self.toast("Address copied", ToastKind::Info);
            }
            WebAction::External => {
                let url = self.browser.as_ref().map(|b| b.current_url()).filter(|u| !u.is_empty()).unwrap_or_else(|| self.web_address.clone());
                tools::open_url(&url);
            }
            WebAction::SendToDownload => {
                let url = self.browser.as_ref().map(|b| b.current_url()).filter(|u| !u.is_empty()).unwrap_or_else(|| self.web_address.clone());
                self.send_to_download(url);
            }
        }

        let rect = ui.available_rect_before_wrap();
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(14, 15, 17));
        p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        if let Some(err) = &self.browser_error {
            p.text(rect.center(), egui::Align2::CENTER_CENTER, format!("The built-in browser could not start.\n{err}\nInstall the Microsoft Edge WebView2 Runtime and restart the app."), FontId::proportional(14.0), MUTED);
        } else if self.browser.is_none() {
            fx::spinner(p, rect.center(), 14.0, self.t, pal.a);
        }
        // Keep the rounded frame visible around the native view.
        Some(rect.shrink(1.5))
    }

    // ============================================================ About

    pub fn about_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        ui.label(fx::heading("About", 30.0, TEXT));
        ui.label(RichText::new("What this app is, what it does, and what it never does.").size(14.5).color(MUTED));
        ui.add_space(16.0);
        fx::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(72.0), Sense::hover());
                fx::logo(ui.painter(), rect.center(), 72.0, pal, self.t, 1.0);
                ui.vertical(|ui| {
                    ui.add_space(6.0);
                    ui.label(fx::heading("MusicXCST Downloader", 22.0, TEXT));
                    ui.label(RichText::new(format!("Version {VERSION}  ·  by B1progame  ·  Free for personal use")).color(MUTED));
                    ui.horizontal(|ui| {
                        fx::badge(ui, "Standalone app", pal.a);
                        fx::badge(ui, "No telemetry", GOOD);
                        fx::badge(ui, "Personal use", fx::WARN);
                    });
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if fx::ghost_button(ui, pal, "Downloader on GitHub", Vec2::new(170.0, 34.0), true).clicked() {
                    tools::open_url("https://github.com/B1progame/musicXCST-down");
                }
                if fx::ghost_button(ui, pal, "Minecraft mod on GitHub", Vec2::new(190.0, 34.0), true).clicked() {
                    tools::open_url("https://github.com/B1progame/musicXCST");
                }
            });
        });
        ui.add_space(14.0);
        for (title, body) in [
            (
                "Usage notice",
                "Use this tool only for music, audio or video you own, have permission to use, or are legally allowed to download. You alone are responsible for what you download.",
            ),
            (
                "Safety boundaries",
                "MusicXCST does not bypass DRM, paywalls, logins, private content, age restrictions or geo-blocks, and it does not hide what it does. Cookies are only read from your own browser when you switch that option on.",
            ),
            (
                "Privacy",
                "No telemetry, no accounts, no ads. Settings and history stay in your user profile. The only network traffic is what you start yourself, plus an update check against GitHub.",
            ),
            (
                "Third-party software",
                "Downloads use yt-dlp (Unlicense), and conversion uses FFmpeg (LGPL/GPL, depending on the build). The built-in browser uses the Microsoft Edge WebView2 Runtime. Each keeps its own license and belongs to its authors.",
            ),
            (
                "Disclaimer",
                "The software is provided as is, without warranty of any kind. B1progame and MusicXCST Downloader are not responsible for downloads of content you do not own or have rights to use.",
            ),
        ] {
            fx::card(ui, |ui| {
                ui.label(fx::heading(title, 16.0, TEXT));
                ui.add_space(2.0);
                ui.label(RichText::new(body).size(13.5).color(MUTED));
            });
            ui.add_space(10.0);
        }
    }

    // ============================================================ Download page extras

    /// The long stream detail grid under the stat tiles.
    pub fn analysis_details(&self, ui: &mut Ui) {
        let Some(a) = &self.analysis else { return };
        let audio = [
            (!a.audio_codec.is_empty()).then(|| a.audio_codec.clone()),
            (a.audio_kbps > 0.0).then(|| format!("{:.0} kbps", a.audio_kbps)),
            (a.audio_sample_rate > 0).then(|| format!("{} Hz", a.audio_sample_rate)),
            (a.audio_channels > 0).then(|| format!("{} ch", a.audio_channels)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" / ");
        let video = [
            (!a.video_codec.is_empty()).then(|| a.video_codec.clone()),
            (a.video_fps > 0.0).then(|| format!("{:.0} fps", a.video_fps)),
            (a.video_bitrate > 0.0).then(|| format!("{:.0} kbps", a.video_bitrate)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" / ");
        let rows = [
            ("Audio details", if audio.is_empty() { "--".to_string() } else { audio }),
            ("Audio size", if a.audio_size.is_empty() { "Unknown".into() } else { a.audio_size.clone() }),
            ("Video details", if video.is_empty() { "--".to_string() } else { video }),
            ("Video size", if a.video_size.is_empty() { "Unknown".into() } else { a.video_size.clone() }),
            ("Streams", format!("{} total / {} video / {} audio", a.formats_count, a.video_count, a.audio_count)),
        ];
        egui::Grid::new("analysis_details").num_columns(2).spacing([20.0, 5.0]).show(ui, |ui| {
            for (k, v) in rows {
                ui.label(RichText::new(k).size(12.5).color(DIM));
                ui.label(RichText::new(v).size(12.5).color(MUTED));
                ui.end_row();
            }
        });
    }

    pub fn formats_list(&mut self, ui: &mut Ui) {
        let Some(a) = &self.analysis else { return };
        let count = a.streams.len().min(40);
        let id = Id::new("formats_open");
        let open: bool = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
        ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, format!("Available formats  ({count})"), FontId::proportional(13.0), if resp.hovered() { TEXT } else { MUTED });
        ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, if open { "Hide" } else { "Show" }, FontId::proportional(12.5), DIM);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            ui.data_mut(|d| d.insert_temp(id, !open));
        }
        if open {
            Frame::new().fill(FIELD).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(10)).stroke(Stroke::new(1.0, BORDER)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().max_height(180.0).id_salt("formats_scroll").show(ui, |ui| {
                    for s in a.streams.iter().take(40) {
                        ui.label(RichText::new(&s.line).monospace().size(11.5).color(MUTED));
                    }
                });
            });
        }
    }

    /// Friendly explanation when a link could not be scanned.
    pub fn analysis_error_card(&mut self, ui: &mut Ui) {
        let Some((summary, guidance, detail)) = self.analysis_error.clone() else { return };
        let pal = self.pal;
        Frame::new().fill(fx::alpha(fx::BAD, 0.07)).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(18)).stroke(Stroke::new(1.0, fx::alpha(fx::BAD, 0.4))).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(fx::heading(&summary, 17.0, fx::BAD));
            ui.add_space(2.0);
            ui.label(RichText::new(&guidance).size(13.5).color(MUTED));
            ui.add_space(6.0);
            let short: String = detail.chars().take(320).collect();
            ui.label(RichText::new(short).monospace().size(11.5).color(DIM));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if fx::ghost_button(ui, pal, "Try again", Vec2::new(110.0, 32.0), true).clicked() {
                    self.start_analyze();
                }
                if fx::ghost_button(ui, pal, "Copy details", Vec2::new(120.0, 32.0), true).clicked() {
                    ui.ctx().copy_text(detail.clone());
                }
            });
        });
    }
}

enum WebAction {
    None,
    Back,
    Forward,
    Reload,
    Stop,
    Zoom(f64),
    Find(String),
    Copy,
    External,
    SendToDownload,
}
