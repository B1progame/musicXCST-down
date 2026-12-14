//! The Download, History and Settings screens.

use crate::app::{App, Tab, Tool, ToastKind, VERSION};
use crate::fx::{self, Icon, Pal, BORDER, DIM, FIELD, GOOD, MUTED, TEXT};
use crate::settings::{self, Settings};
use crate::tools;
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Id, Margin, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, Vec2,
};
use std::time::Duration;

fn page_header(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.label(fx::heading(title, 30.0, TEXT));
    ui.label(RichText::new(subtitle).size(14.5).color(MUTED));
    ui.add_space(16.0);
}

fn progress_bar(ui: &mut Ui, pal: Pal, frac: f32, height: f32) {
    let id = ui.next_auto_id();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same((height / 2.0) as u8), FIELD);
    let shown = ui.ctx().animate_value_with_time(id, frac, 0.3);
    if shown > 0.002 {
        let fill = Rect::from_min_size(rect.min, Vec2::new((rect.width() * shown).max(height), height));
        fx::gradient_pill(p, fill, pal.a, pal.b);
        fx::glow(p, Pos2::new(fill.right(), fill.center().y), 26.0, fx::alpha(pal.b, 0.5));
    }
}

fn stat_tile(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    Frame::new().fill(FIELD).corner_radius(CornerRadius::same(10)).inner_margin(Margin::symmetric(12, 8)).stroke(Stroke::new(1.0, BORDER)).show(ui, |ui| {
        ui.set_min_width(88.0);
        ui.label(RichText::new(label.to_uppercase()).font(fx::bold(10.5)).color(DIM));
        ui.label(RichText::new(value).font(fx::bold(16.0)).color(color));
    });
}

fn centered_label(ui: &mut Ui, text: RichText) {
    ui.vertical_centered(|ui| {
        ui.label(text);
    });
}

impl App {
    // ============================================================ Download

    pub fn download_page(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| page_header(ui, "Download", "Paste a link, scan it, and save it in the format you want."));
            ui.with_layout(egui::Layout::right_to_left(Align::TOP), |ui| {
                if fx::ghost_button(ui, self.pal, "Open folder", Vec2::new(116.0, 32.0), true).clicked() {
                    let target = match &self.dl.done { Some(p) => p.to_string_lossy().into_owned(), None => self.folder.clone() };
                    tools::reveal(&target);
                }
            });
        });
        self.setup_banner(ui);
        self.link_card(ui);
        ui.add_space(14.0);
        // Progress sits right under the link box so it is never off-screen.
        if self.dl.running || self.dl.done.is_some() || self.dl.error.is_some() {
            self.progress_card(ui);
            ui.add_space(14.0);
        }
        if self.analyzing {
            self.skeleton_card(ui);
        } else if self.analysis_error.is_some() {
            self.analysis_error_card(ui);
        } else if self.analysis.is_some() {
            self.analysis_card(ui);
            ui.add_space(4.0);
            self.formats_list(ui);
            ui.add_space(10.0);
            self.options_card(ui);
            ui.add_space(14.0);
            self.action_row(ui);
        } else {
            self.empty_state(ui);
        }
        ui.add_space(14.0);
        self.log_panel(ui);
    }

    fn setup_banner(&mut self, ui: &mut Ui) {
        if !self.missing_tools() && self.installing.is_none() {
            return;
        }
        let pal = self.pal;
        let motion = self.settings.motion_enabled;
        Frame::new()
            .fill(fx::alpha(pal.a, 0.07))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(18))
            .stroke(Stroke::new(1.0, fx::alpha(pal.a, 0.45)))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    fx::icon(ui.painter(), Icon::Bolt, ui.cursor().left_center() + Vec2::new(10.0, 0.0), 9.0, pal.a);
                    ui.add_space(26.0);
                    ui.label(fx::heading("Finish setup", 17.0, TEXT));
                });
                let mut missing = Vec::new();
                if self.tools.ytdlp.is_none() {
                    missing.push("yt-dlp (the download engine)");
                }
                if !self.tools.ffmpeg.ready {
                    missing.push("FFmpeg (conversion)");
                }
                if let Some(inst) = &self.installing {
                    let name = if inst.which == Tool::Ytdlp { "yt-dlp" } else { "FFmpeg" };
                    ui.label(RichText::new(format!("Installing {name}...  {}", inst.text)).color(MUTED));
                    ui.add_space(4.0);
                    progress_bar(ui, pal, inst.frac, 8.0);
                } else {
                    ui.label(RichText::new(format!("Missing: {}. Both install into the app's own folder and need no admin rights.", missing.join(" and "))).color(MUTED));
                    ui.add_space(6.0);
                    if fx::primary_button(ui, pal, "Install everything", true, Vec2::new(210.0, 42.0), motion).clicked() {
                        self.install_everything();
                    }
                }
            });
        ui.add_space(14.0);
    }

    fn link_card(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let motion = self.settings.motion_enabled;
        let mut enter = false;
        let mut analyze_clicked = false;
        let analyzing = self.analyzing;
        let t = ui.input(|i| i.time) as f32;
        let card_rect_before = ui.cursor();
        fx::card(ui, |ui| {
            fx::label_small(ui, "Link");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let focused = ui.memory(|m| m.has_focus(self.url_id));
                let btn_w = 150.0;
                let field_w = (ui.available_width() - btn_w - ui.spacing().item_spacing.x).max(120.0);
                ui.allocate_ui(Vec2::new(field_w, 44.0), |ui| {
                    fx::field(ui, pal, focused, |ui| {
                        ui.set_width(field_w - 30.0);
                        let edit = egui::TextEdit::singleline(&mut self.url)
                            .id(self.url_id)
                            .hint_text("https://  Paste a YouTube, SoundCloud, Bandcamp or other link")
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .font(FontId::proportional(15.5));
                        let r = ui.add(edit);
                        if self.focus_url {
                            r.request_focus();
                            self.focus_url = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            enter = true;
                        }
                    });
                });
                let label = if analyzing { "Scanning..." } else { "Analyze" };
                if fx::primary_button(ui, pal, label, !analyzing, Vec2::new(btn_w, 44.0), motion).clicked() {
                    analyze_clicked = true;
                }
            });
        });
        // A light that travels around the card border while a link is being scanned.
        if analyzing {
            let rect = ui.min_rect();
            let _ = card_rect_before;
            let p = ui.painter();
            let perimeter = 2.0 * (rect.width() + rect.height());
            let head = (t * 0.55).fract() * perimeter;
            let point_at = |d: f32| {
                let d = d.rem_euclid(perimeter);
                if d < rect.width() {
                    Pos2::new(rect.left() + d, rect.top())
                } else if d < rect.width() + rect.height() {
                    Pos2::new(rect.right(), rect.top() + d - rect.width())
                } else if d < 2.0 * rect.width() + rect.height() {
                    Pos2::new(rect.right() - (d - rect.width() - rect.height()), rect.bottom())
                } else {
                    Pos2::new(rect.left(), rect.bottom() - (d - 2.0 * rect.width() - rect.height()))
                }
            };
            for i in 0..28 {
                let k = i as f32 / 28.0;
                let a = point_at(head - k * 160.0);
                let b = point_at(head - (k + 1.0 / 28.0) * 160.0);
                p.add(Shape::line_segment([a, b], Stroke::new(2.5, fx::alpha(pal.at(k), (1.0 - k) * 0.95))));
            }
            ui.ctx().request_repaint();
        }
        if enter || analyze_clicked {
            self.start_analyze();
        }
    }

    fn empty_state(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 170.0), Sense::hover());
            let eq = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 56.0), Vec2::new(210.0, 70.0));
            fx::equalizer(ui.painter(), eq, self.t, 0.5, pal, 22);
            ui.painter().text(Pos2::new(rect.center().x, rect.top() + 118.0), egui::Align2::CENTER_CENTER, "Paste a link to begin", fx::bold(17.0), TEXT);
            ui.painter().text(
                Pos2::new(rect.center().x, rect.top() + 142.0),
                egui::Align2::CENTER_CENTER,
                "Ctrl+L focuses the link box  ·  Ctrl+Enter analyzes or downloads  ·  Esc cancels",
                FontId::proportional(12.5),
                DIM,
            );
        });
    }

    fn skeleton_card(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            ui.horizontal_top(|ui| {
                fx::shimmer_block(ui, Vec2::new(240.0, 135.0), pal);
                ui.vertical(|ui| {
                    fx::shimmer_block(ui, Vec2::new(340.0, 22.0), pal);
                    fx::shimmer_block(ui, Vec2::new(200.0, 14.0), pal);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for _ in 0..4 {
                            fx::shimmer_block(ui, Vec2::new(96.0, 50.0), pal);
                        }
                    });
                    ui.add_space(4.0);
                    let secs = self.analyze_since.elapsed().as_secs();
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        fx::spinner(ui.painter(), rect.center(), 6.0, self.t, pal.a);
                        ui.label(RichText::new(format!("Reading streams from the site...  {secs}s")).size(13.0).color(MUTED));
                    });
                });
            });
        });
    }

    fn analysis_card(&mut self, ui: &mut Ui) {
        let Some(a) = self.analysis.clone() else { return };
        let pal = self.pal;
        let k = fx::ease_out(self.analysis_since.elapsed().as_secs_f32() / 0.55);
        if k < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.scope(|ui| {
            ui.set_opacity(k);
            ui.add_space((1.0 - k) * 18.0);
            fx::card(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let tsize = Vec2::new(240.0, 135.0);
                    match &self.thumb {
                        Some(tex) => {
                            let tk = fx::ease_out(self.analysis_since.elapsed().as_secs_f32() / 0.7);
                            ui.add(egui::Image::new((tex.id(), tsize)).corner_radius(CornerRadius::same(10)).tint(Color32::WHITE.gamma_multiply(0.4 + 0.6 * tk)));
                        }
                        None => fx::shimmer_block(ui, tsize, pal),
                    }
                    ui.vertical(|ui| {
                        ui.label(fx::heading(&a.title, 19.0, TEXT));
                        ui.label(RichText::new(format!("{}  ·  {}", a.uploader, a.duration_text)).color(MUTED));
                        if a.long_warning {
                            fx::badge(ui, &format!("Long: over {} min", self.settings.max_duration_warning_minutes), fx::WARN);
                        }
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            let audio = ui.ctx().animate_value_with_time(Id::new("st_audio"), a.audio_kbps as f32, 0.9);
                            stat_tile(ui, "Best audio", &if a.audio_kbps > 0.0 { format!("{audio:.0} kbps") } else { "Unknown".into() }, TEXT);
                            stat_tile(ui, "Dolby Atmos", if a.atmos { "Yes" } else { "No" }, if a.atmos { GOOD } else { MUTED });
                            let height = ui.ctx().animate_value_with_time(Id::new("st_video"), a.video_height as f32, 0.9);
                            let fps = if a.video_fps > 0.0 { format!(" {:.0}", a.video_fps) } else { String::new() };
                            stat_tile(ui, "Best video", &if a.video_height > 0 { format!("{height:.0}p{fps}") } else { "None".into() }, TEXT);
                            let streams = ui.ctx().animate_value_with_time(Id::new("st_streams"), a.formats_count as f32, 0.9);
                            stat_tile(ui, "Streams", &format!("{streams:.0}"), TEXT);
                        });
                        ui.add_space(4.0);
                        self.analysis_details(ui);
                    });
                });
            });
        });
    }

    fn options_card(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            fx::label_small(ui, "What to save");
            ui.add_space(2.0);
            let modes = ["audio", "video-audio", "video"];
            let current = modes.iter().position(|m| *m == self.mode).unwrap_or(0);
            if let Some(i) = fx::segmented(ui, pal, "mode", &["Audio only", "Video + audio", "Video only"], current, 460.0_f32.min(ui.available_width())) {
                self.set_mode(modes[i]);
            }
            ui.add_space(6.0);

            fx::label_small(ui, "Format");
            let audio = self.mode == "audio";
            let formats: &[&str] = if audio { &settings::AUDIO_FORMATS } else { &settings::VIDEO_FORMATS };
            ui.horizontal_wrapped(|ui| {
                for f in formats {
                    if fx::chip(ui, pal, &f.to_uppercase(), self.format == *f).clicked() {
                        self.format = f.to_string();
                        self.settings.default_format = f.to_string();
                        self.sync_filename_extension();
                    }
                }
            });
            ui.add_space(6.0);

            fx::label_small(ui, "Quality");
            if audio {
                let opts = ["audio-best", "audio-small"];
                let cur = opts.iter().position(|o| *o == self.audio_quality).unwrap_or(0);
                if let Some(i) = fx::segmented(ui, pal, "aq", &["Best quality", "Smaller file"], cur, 320.0) {
                    self.audio_quality = opts[i].to_string();
                    self.settings.default_quality = self.audio_quality.clone();
                }
            } else {
                ui.horizontal_wrapped(|ui| {
                    for q in settings::VIDEO_QUALITIES {
                        let label = if q == "best" { "Best".to_string() } else { format!("{q}p") };
                        if fx::chip(ui, pal, &label, self.video_quality == q).clicked() {
                            self.video_quality = q.to_string();
                            self.settings.default_video_quality = q.to_string();
                        }
                    }
                });
            }
            ui.add_space(8.0);

            ui.columns(2, |cols| {
                fx::label_small(&mut cols[0], "Save to");
                let focused = cols[0].memory(|m| m.has_focus(Id::new("folder_input")));
                cols[0].horizontal(|ui| {
                    let w = (ui.available_width() - 50.0).max(80.0);
                    ui.allocate_ui(Vec2::new(w, 40.0), |ui| {
                        fx::field(ui, pal, focused, |ui| {
                            ui.set_width(w - 30.0);
                            ui.add(egui::TextEdit::singleline(&mut self.folder).id(Id::new("folder_input")).frame(egui::Frame::NONE).desired_width(f32::INFINITY));
                        });
                    });
                    if fx::icon_button(ui, pal, Icon::Folder, "Choose folder (Ctrl+O)", false).clicked() {
                        self.choose_folder();
                    }
                });
                fx::label_small(&mut cols[1], "File name");
                let focused = cols[1].memory(|m| m.has_focus(Id::new("name_input")));
                fx::field(&mut cols[1], pal, focused, |ui| {
                    ui.set_width(ui.available_width() - 30.0);
                    ui.add(egui::TextEdit::singleline(&mut self.filename).id(Id::new("name_input")).frame(egui::Frame::NONE).desired_width(f32::INFINITY));
                });
            });
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                fx::toggle(ui, pal, &mut self.legal);
                ui.label(RichText::new("I confirm I have the right to download this content.").color(TEXT));
            });
            ui.horizontal(|ui| {
                fx::toggle(ui, pal, &mut self.overwrite);
                ui.label(RichText::new("Overwrite if the file already exists").color(MUTED));
            });
        });
    }

    fn action_row(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let motion = self.settings.motion_enabled;
        let verdict = self.can_download();
        ui.horizontal(|ui| {
            if self.dl.running {
                if fx::ghost_button(ui, pal, "Cancel  (Esc)", Vec2::new(150.0, 48.0), true).clicked() {
                    self.cancel_download();
                }
                ui.label(RichText::new("Downloading...").color(MUTED));
            } else {
                if fx::primary_button(ui, pal, "Download", verdict.is_ok(), Vec2::new(210.0, 48.0), motion).clicked() {
                    self.start_download();
                }
                if let Err(reason) = verdict {
                    ui.label(RichText::new(reason).size(13.0).color(if reason.contains("Analyze") { fx::WARN } else { DIM }));
                }
            }
        });
    }

    fn progress_card(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let ctx = ui.ctx().clone();
        let running = self.dl.running;
        let done = self.dl.done.is_some();
        let failed = self.dl.error.is_some();
        let shown = ctx.animate_value_with_time(Id::new("pct"), self.dl.percent, 0.35);
        let border = if done { fx::alpha(GOOD, 0.5) } else if failed { fx::alpha(fx::BAD, 0.5) } else { BORDER };
        Frame::new().fill(fx::CARD).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(18)).stroke(Stroke::new(1.0, border)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 190.0), Sense::hover());
            let p = ui.painter().clone();
            let speed_hint = if running && !self.dl.speed.is_empty() { 1.0 } else if running { 0.6 } else { 0.0 };
            let energy = if done { 0.1 } else { 0.18 + 0.7 * speed_hint };
            if running || done {
                let eq = Rect::from_min_max(Pos2::new(rect.left() + 210.0, rect.bottom() - 54.0), Pos2::new(rect.right(), rect.bottom()));
                fx::equalizer(&p, eq, self.t, energy, pal, 36);
            }
            let center = Pos2::new(rect.left() + 94.0, rect.center().y);
            self.ring_center = Some(center);
            if running {
                fx::glow(&p, center, 120.0, fx::alpha(pal.a, 0.13));
            } else if done {
                fx::glow(&p, center, 130.0, fx::alpha(GOOD, 0.15));
            }
            fx::ring(&p, center, 74.0, 10.0, if done { 1.0 } else { shown / 100.0 }, pal, Color32::from_rgb(45, 46, 52), done);
            if done {
                let k = fx::ease_out(self.dl.finished.map(|f| f.elapsed().as_secs_f32()).unwrap_or(1.0) / 0.6);
                let pts = [center + Vec2::new(-24.0, 2.0), center + Vec2::new(-7.0, 20.0), center + Vec2::new(26.0, -18.0)];
                let s1 = (k * 1.7).min(1.0);
                let s2 = ((k * 1.7 - 0.7) / 1.0).clamp(0.0, 1.0);
                let mid = pts[0] + (pts[1] - pts[0]) * s1;
                let mut line = vec![pts[0], mid];
                if s2 > 0.0 {
                    line.push(pts[1] + (pts[2] - pts[1]) * s2);
                }
                p.add(Shape::line(line, Stroke::new(7.0, GOOD)));
            } else if failed {
                let s = Stroke::new(7.0, fx::BAD);
                p.line_segment([center + Vec2::new(-17.0, -17.0), center + Vec2::new(17.0, 17.0)], s);
                p.line_segment([center + Vec2::new(17.0, -17.0), center + Vec2::new(-17.0, 17.0)], s);
            } else {
                p.text(center + Vec2::new(0.0, -5.0), egui::Align2::CENTER_CENTER, format!("{:.0}%", shown), fx::bold(36.0), TEXT);
                p.text(center + Vec2::new(0.0, 24.0), egui::Align2::CENTER_CENTER, self.dl.stage.to_uppercase(), fx::bold(10.5), MUTED);
            }

            let right = Rect::from_min_max(Pos2::new(rect.left() + 210.0, rect.top() + 6.0), Pos2::new(rect.right(), rect.bottom() - 58.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
                if done {
                    ui.label(fx::heading("Saved", 24.0, GOOD));
                    let path = self.dl.done.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.add(egui::Label::new(RichText::new(&path).size(12.5).color(MUTED)).truncate());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if fx::ghost_button(ui, pal, "Open folder", Vec2::new(116.0, 34.0), true).clicked() {
                            tools::reveal(&path);
                        }
                        if fx::ghost_button(ui, pal, "Copy path", Vec2::new(100.0, 34.0), true).clicked() {
                            ui.ctx().copy_text(path.clone());
                            self.toast("Path copied", ToastKind::Info);
                        }
                        if fx::ghost_button(ui, pal, "New download", Vec2::new(124.0, 34.0), true).clicked() {
                            self.url.clear();
                            self.analysis = None;
                            self.thumb = None;
                            self.dl = Default::default();
                            self.focus_url = true;
                        }
                    });
                } else if failed {
                    ui.label(fx::heading("Download failed", 22.0, fx::BAD));
                    let msg = self.dl.error.clone().unwrap_or_default();
                    ui.label(RichText::new(msg).size(13.0).color(MUTED));
                    ui.add_space(6.0);
                    if fx::ghost_button(ui, pal, "Try again", Vec2::new(116.0, 34.0), true).clicked() {
                        self.dl = Default::default();
                        self.start_download();
                    }
                } else {
                    ui.label(fx::heading(&self.dl.stage, 22.0, TEXT));
                    ui.label(RichText::new(&self.dl.detail).size(13.0).color(MUTED));
                    ui.add_space(8.0);
                    let elapsed = self.dl.started.map(|s| s.elapsed().as_secs()).unwrap_or(0);
                    ui.horizontal(|ui| {
                        stat_tile(ui, "Speed", if self.dl.speed.is_empty() { "--" } else { &self.dl.speed }, TEXT);
                        stat_tile(ui, "Time left", if self.dl.eta.is_empty() { "--" } else { &self.dl.eta }, TEXT);
                        stat_tile(ui, "Elapsed", &format!("{}:{:02}", elapsed / 60, elapsed % 60), TEXT);
                    });
                }
            });
        });
        if running {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }

    fn log_panel(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
        let hov = ui.ctx().animate_bool_with_time(Id::new("log_h"), resp.hovered(), 0.12);
        fx::icon(ui.painter(), Icon::Terminal, Pos2::new(rect.left() + 12.0, rect.center().y), 7.0, fx::mix(DIM, pal.a, hov));
        ui.painter().text(
            Pos2::new(rect.left() + 30.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("Activity log  ({})", self.log.len()),
            FontId::proportional(13.0),
            fx::mix(MUTED, TEXT, hov),
        );
        ui.painter().text(Pos2::new(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, if self.show_log { "Hide" } else { "Show" }, FontId::proportional(12.5), DIM);
        if self.show_log && !self.log.is_empty() {
            let clear = Rect::from_center_size(Pos2::new(rect.right() - 70.0, rect.center().y), Vec2::new(52.0, 22.0));
            let r = ui.interact(clear, Id::new("log_clear"), Sense::click());
            ui.painter().text(clear.center(), egui::Align2::CENTER_CENTER, "Clear", FontId::proportional(12.5), if r.hovered() { fx::BAD } else { DIM });
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.log.clear();
                return;
            }
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.show_log = !self.show_log;
        }
        let open = ui.ctx().animate_bool_with_time(Id::new("log_open"), self.show_log, 0.22);
        if open > 0.01 {
            ui.scope(|ui| {
                ui.set_opacity(open);
                Frame::new().fill(Color32::from_rgb(19, 20, 22)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(12)).stroke(Stroke::new(1.0, BORDER)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().max_height(180.0 * open).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                        if self.log.is_empty() {
                            ui.label(RichText::new("Nothing yet.").monospace().color(DIM));
                        }
                        for line in &self.log {
                            ui.label(RichText::new(line).monospace().size(12.0).color(MUTED));
                        }
                    });
                });
            });
        }
    }

    // ============================================================ History

    pub fn history_page(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        page_header(ui, "History", "Everything you downloaded with this app.");
        if self.history.is_empty() {
            fx::card(ui, |ui| {
                ui.add_space(24.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::hover());
                fx::equalizer(ui.painter(), Rect::from_center_size(rect.center(), Vec2::new(140.0, 44.0)), self.t, 0.25, pal, 14);
                centered_label(ui, RichText::new("Nothing downloaded yet").font(fx::bold(17.0)).color(TEXT));
                centered_label(ui, RichText::new("Finished and failed downloads show up here.").color(MUTED));
                ui.add_space(24.0);
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} entries", self.history.len())).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if fx::ghost_button(ui, pal, "Clear all", Vec2::new(96.0, 32.0), true).clicked() {
                    self.history.clear();
                    settings::save_history(&self.history);
                }
            });
        });
        ui.add_space(6.0);

        enum Act {
            Open(usize),
            Copy(usize),
            Reuse(usize),
            Remove(usize),
        }
        let mut act: Option<Act> = None;
        let since = self.tab_since.elapsed().as_secs_f32();
        for (i, item) in self.history.iter().enumerate() {
            let k = fx::ease_out((since - i.min(14) as f32 * 0.04) / 0.3);
            if k < 1.0 {
                ui.ctx().request_repaint();
            }
            ui.scope(|ui| {
                ui.set_opacity(k);
                ui.add_space((1.0 - k) * 10.0);
                let ok = item.status == "success";
                Frame::new().fill(fx::CARD).corner_radius(CornerRadius::same(12)).inner_margin(Margin::symmetric(16, 12)).stroke(Stroke::new(1.0, BORDER)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        let c = if ok { GOOD } else { fx::BAD };
                        ui.painter().circle_filled(r.center(), 15.0, fx::alpha(c, 0.14));
                        fx::icon(ui.painter(), if ok { Icon::Check } else { Icon::Close }, r.center(), 7.0, c);
                        let text_w = (ui.available_width() - 190.0).max(100.0);
                        ui.vertical(|ui| {
                            ui.set_width(text_w);
                            ui.add(egui::Label::new(RichText::new(&item.title).font(fx::bold(15.0)).color(TEXT)).truncate());
                            ui.add(egui::Label::new(RichText::new(format!("{}  ·  {}", item.selected_format, item.pretty_time())).size(12.5).color(MUTED)).truncate());
                        });
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            if fx::icon_button(ui, pal, Icon::Trash, "Remove from history", true).clicked() {
                                act = Some(Act::Remove(i));
                            }
                            if fx::icon_button(ui, pal, Icon::Retry, "Use this link again", false).clicked() {
                                act = Some(Act::Reuse(i));
                            }
                            if fx::icon_button(ui, pal, Icon::Copy, "Copy link", false).clicked() {
                                act = Some(Act::Copy(i));
                            }
                            if ok && fx::icon_button(ui, pal, Icon::Folder, "Show in folder", false).clicked() {
                                act = Some(Act::Open(i));
                            }
                        });
                    });
                });
            });
            ui.add_space(2.0);
        }
        match act {
            Some(Act::Open(i)) => tools::reveal(&self.history[i].output_path),
            Some(Act::Copy(i)) => {
                ui.ctx().copy_text(self.history[i].source_url.clone());
                self.toast("Link copied", ToastKind::Info);
            }
            Some(Act::Reuse(i)) => {
                self.url = self.history[i].source_url.clone();
                self.tab = Tab::Download;
                self.focus_url = true;
            }
            Some(Act::Remove(i)) => {
                self.history.remove(i);
                settings::save_history(&self.history);
            }
            None => {}
        }
    }

    // ============================================================ Settings

    pub fn settings_page(&mut self, ui: &mut Ui) {
        page_header(ui, "Settings", "Everything saves the moment you change it.");
        self.appearance_section(ui);
        ui.add_space(14.0);
        self.downloads_section(ui);
        ui.add_space(14.0);
        self.tools_section(ui);
        ui.add_space(14.0);
        self.cookies_section(ui);
        ui.add_space(14.0);
        self.about_section(ui);
    }

    fn section_title(&self, ui: &mut Ui, title: &str, sub: &str) {
        ui.label(fx::heading(title, 18.0, TEXT));
        ui.label(RichText::new(sub).size(13.0).color(MUTED));
        ui.add_space(8.0);
    }

    fn setting_row(ui: &mut Ui, title: &str, desc: &str, control: impl FnOnce(&mut Ui)) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 260.0).max(180.0));
                ui.label(RichText::new(title).color(TEXT));
                if !desc.is_empty() {
                    ui.label(RichText::new(desc).size(12.5).color(DIM));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), control);
        });
        ui.add_space(2.0);
    }

    fn appearance_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            self.section_title(ui, "Appearance", "Pick the accent colour that tints the whole app.");
            ui.horizontal(|ui| {
                const PRESETS: [&str; 7] = ["#56f0ff", "#39e075", "#ffb84d", "#ff5c62", "#b48cff", "#ff7ad9", "#6aa8ff"];
                for hex in PRESETS {
                    let [r, g, b] = settings::parse_hex(hex).unwrap_or([255, 255, 255]);
                    let color = Color32::from_rgb(r, g, b);
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    let selected = !self.settings.rainbow_accent && self.settings.accent_color.eq_ignore_ascii_case(hex);
                    let k = ui.ctx().animate_bool_with_time(resp.id.with("s"), selected, 0.18);
                    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
                    ui.painter().circle_filled(rect.center(), 11.0 + 1.5 * h, color);
                    ui.painter().circle_stroke(rect.center(), 14.5, Stroke::new(2.0, fx::alpha(color, k)));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.settings.accent_color = hex.to_string();
                        self.settings.rainbow_accent = false;
                    }
                }
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                for i in 0..24 {
                    let a0 = i as f32 / 24.0 * std::f32::consts::TAU;
                    let a1 = (i as f32 + 1.2) / 24.0 * std::f32::consts::TAU;
                    let c = fx::hsv(i as f32 / 24.0, 0.7, 1.0);
                    ui.painter().add(Shape::line(vec![rect.center() + Vec2::angled(a0) * 9.0, rect.center() + Vec2::angled(a1) * 9.0], Stroke::new(5.0, c)));
                }
                let k = ui.ctx().animate_bool_with_time(resp.id.with("s"), self.settings.rainbow_accent, 0.18);
                ui.painter().circle_stroke(rect.center(), 14.5, Stroke::new(2.0, fx::alpha(Color32::WHITE, k)));
                if resp.on_hover_text("Rainbow: the accent slowly cycles").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.settings.rainbow_accent = !self.settings.rainbow_accent;
                }
            });
            ui.add_space(8.0);
            Self::setting_row(ui, "Motion and effects", "Aurora background, animations and confetti. Turn off for a calm, static UI.", |ui| {
                fx::toggle(ui, pal, &mut self.settings.motion_enabled);
            });
            Self::setting_row(ui, "Start screen", "Show the intro animation when the app opens.", |ui| {
                fx::toggle(ui, pal, &mut self.settings.show_start_screen);
            });
        });
    }

    fn downloads_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            self.section_title(ui, "Downloads", "Defaults for new downloads.");
            Self::setting_row(ui, "Default folder", &self.settings.default_output_folder.clone(), |ui| {
                if fx::ghost_button(ui, pal, "Browse", Vec2::new(90.0, 32.0), true).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.settings.default_output_folder = p.to_string_lossy().into_owned();
                        self.folder = self.settings.default_output_folder.clone();
                    }
                }
            });
            Self::setting_row(ui, "Open the folder when a download finishes", "", |ui| {
                fx::toggle(ui, pal, &mut self.settings.open_folder_after_download);
            });
            Self::setting_row(ui, "Warn for long media", "Shows a badge when a link is longer than this.", |ui| {
                ui.add(egui::DragValue::new(&mut self.settings.max_duration_warning_minutes).range(1..=1440).suffix(" min"));
            });
            Self::setting_row(ui, "Keep yt-dlp up to date", "Installs new yt-dlp versions in the background at startup. YouTube changes often.", |ui| {
                fx::toggle(ui, pal, &mut self.settings.auto_update_ytdlp);
            });
            Self::setting_row(ui, "Log detail", "How much the log file in the data folder records.", |ui| {
                let levels = ["DEBUG", "INFO", "WARNING", "ERROR"];
                let cur = levels.iter().position(|l| *l == self.settings.logging_level.to_uppercase()).unwrap_or(1);
                if let Some(i) = fx::segmented(ui, pal, "loglevel", &["Debug", "Info", "Warning", "Error"], cur, 280.0) {
                    self.settings.logging_level = levels[i].to_string();
                }
            });
        });
    }

    fn tools_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        let motion = self.settings.motion_enabled;
        fx::card(ui, |ui| {
            self.section_title(ui, "Tools", "The app runs yt-dlp and FFmpeg. It can install and update both for you.");

            // yt-dlp
            let installing_y = self.installing.as_ref().filter(|i| i.which == Tool::Ytdlp).map(|i| (i.frac, i.text.clone()));
            ui.horizontal(|ui| {
                fx::dot(ui, if self.tools.ytdlp.is_some() { GOOD } else { fx::BAD }, false);
                ui.label(fx::heading("yt-dlp", 15.0, TEXT));
                if self.tools.ytdlp.is_some() {
                    fx::badge(ui, &self.tools.ytdlp_version.clone(), pal.a);
                    if self.ytdlp_outdated() {
                        fx::badge(ui, &format!("{} available", self.ytdlp_latest.clone().unwrap_or_default()), fx::WARN);
                    }
                }
            });
            if let Some(path) = &self.tools.ytdlp {
                ui.label(RichText::new(path.to_string_lossy()).size(12.0).color(DIM));
            }
            if let Some((frac, text)) = installing_y {
                progress_bar(ui, pal, frac, 8.0);
                ui.label(RichText::new(text).size(12.5).color(MUTED));
            } else {
                ui.horizontal(|ui| {
                    let label = if self.tools.ytdlp.is_none() { "Install yt-dlp" } else if self.ytdlp_outdated() { "Update yt-dlp" } else { "Reinstall" };
                    let primary = self.tools.ytdlp.is_none() || self.ytdlp_outdated();
                    let enabled = self.installing.is_none();
                    let clicked = if primary {
                        fx::primary_button(ui, pal, label, enabled, Vec2::new(160.0, 36.0), motion).clicked()
                    } else {
                        fx::ghost_button(ui, pal, label, Vec2::new(120.0, 36.0), enabled).clicked()
                    };
                    if clicked {
                        self.install_tool(Tool::Ytdlp);
                    }
                    if let Some(e) = &self.ytdlp_check_error {
                        ui.label(RichText::new(format!("Update check failed: {e}")).size(12.0).color(DIM));
                    }
                });
            }
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);

            // FFmpeg
            let installing_f = self.installing.as_ref().filter(|i| i.which == Tool::Ffmpeg).map(|i| (i.frac, i.text.clone()));
            ui.horizontal(|ui| {
                fx::dot(ui, if self.tools.ffmpeg.ready { GOOD } else { fx::BAD }, false);
                ui.label(fx::heading("FFmpeg", 15.0, TEXT));
                if self.tools.ffmpeg.ready {
                    fx::badge(ui, "ready", GOOD);
                }
            });
            ui.label(RichText::new(self.tools.ffmpeg.ffmpeg_version.clone()).size(12.0).color(DIM));
            let modes = ["system", "custom", "managed"];
            let cur = modes.iter().position(|m| *m == self.settings.ffmpeg_mode).unwrap_or(0);
            if let Some(i) = fx::segmented(ui, pal, "ffmode", &["From PATH", "Custom path", "App-managed"], cur, 400.0) {
                self.settings.ffmpeg_mode = modes[i].to_string();
            }
            ui.horizontal(|ui| {
                if fx::ghost_button(ui, pal, "Test FFmpeg", Vec2::new(120.0, 30.0), true).clicked() {
                    let status = tools::probe_ffmpeg(&self.settings.ffmpeg_mode, &self.settings.custom_ffmpeg_path);
                    self.ffmpeg_test = Some(if status.ready { format!("FFmpeg and ffprobe work. {}", status.ffmpeg_version) } else { "FFmpeg or ffprobe could not be started with these settings.".to_string() });
                }
                if let Some(t) = &self.ffmpeg_test {
                    ui.label(RichText::new(t).size(12.0).color(MUTED));
                }
            });
            if self.settings.ffmpeg_mode == "custom" {
                ui.horizontal(|ui| {
                    let focused = ui.memory(|m| m.has_focus(Id::new("ffpath")));
                    let w = (ui.available_width() - 110.0).max(100.0);
                    ui.allocate_ui(Vec2::new(w, 38.0), |ui| {
                        fx::field(ui, pal, focused, |ui| {
                            ui.set_width(w - 30.0);
                            ui.add(egui::TextEdit::singleline(&mut self.settings.custom_ffmpeg_path).id(Id::new("ffpath")).hint_text("C:\\path\\to\\ffmpeg.exe").frame(egui::Frame::NONE).desired_width(f32::INFINITY));
                        });
                    });
                    if fx::ghost_button(ui, pal, "Browse", Vec2::new(90.0, 32.0), true).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("FFmpeg executable", &["exe"]).pick_file() {
                            self.settings.custom_ffmpeg_path = p.to_string_lossy().into_owned();
                        }
                    }
                });
            }
            if self.settings.ffmpeg_mode == "managed" || !self.tools.ffmpeg.ready {
                if let Some((frac, text)) = installing_f {
                    progress_bar(ui, pal, frac, 8.0);
                    ui.label(RichText::new(text).size(12.5).color(MUTED));
                } else if fx::ghost_button(ui, pal, "Download FFmpeg (about 90 MB)", Vec2::new(260.0, 36.0), self.installing.is_none()).clicked() {
                    self.install_tool(Tool::Ffmpeg);
                }
            }
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                fx::dot(ui, if self.tools.js.is_some() { GOOD } else { DIM }, false);
                ui.label(fx::heading("JavaScript runtime", 15.0, TEXT));
                fx::badge(ui, &self.tools.js.clone().unwrap_or_else(|| "not found".into()), if self.tools.js.is_some() { GOOD } else { DIM });
            });
            ui.label(RichText::new("YouTube sometimes needs Deno 2.3+ or Node.js 22+ for its challenge solver. Install one and restart the app if extraction fails.").size(12.5).color(DIM));
        });
    }

    fn cookies_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            self.section_title(ui, "Sign-in cookies", "Only used when a site says a sign-in is needed. Never uploaded anywhere.");
            Self::setting_row(ui, "Try browser cookies", "Retry with your installed browsers' cookies after a sign-in error.", |ui| {
                fx::toggle(ui, pal, &mut self.settings.use_browser_cookies);
            });
            Self::setting_row(ui, "Browser", "Auto tries every detected browser.", |ui| {
                egui::ComboBox::from_id_salt("cookie_source").selected_text(self.settings.browser_cookie_source.clone()).show_ui(ui, |ui| {
                    for b in settings::COOKIE_SOURCES {
                        ui.selectable_value(&mut self.settings.browser_cookie_source, b.to_string(), b);
                    }
                });
            });
            let cookie_desc = if self.settings.cookie_file_path.is_empty() {
                "No file selected. A cookies.txt export is tried before any browser.".to_string()
            } else {
                self.settings.cookie_file_path.clone()
            };
            Self::setting_row(
                ui,
                "Cookies file",
                &cookie_desc,
                |ui| {
                    if !self.settings.cookie_file_path.is_empty() && fx::ghost_button(ui, pal, "Clear", Vec2::new(70.0, 32.0), true).clicked() {
                        self.settings.cookie_file_path.clear();
                    }
                    if fx::ghost_button(ui, pal, "How to export", Vec2::new(116.0, 32.0), true).clicked() {
                        tools::open_url("https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp");
                    }
                    if fx::ghost_button(ui, pal, "Choose file", Vec2::new(110.0, 32.0), true).clicked() {
                        if let Some(p) = rfd::FileDialog::new().add_filter("Netscape cookies", &["txt", "cookies"]).pick_file() {
                            self.settings.cookie_file_path = p.to_string_lossy().into_owned();
                        }
                    }
                },
            );
        });
    }

    fn about_section(&mut self, ui: &mut Ui) {
        let pal = self.pal;
        fx::card(ui, |ui| {
            self.section_title(ui, "About and updates", &format!("MusicXCST Downloader {VERSION} by B1progame, built in Rust."));
            let mut start_update = false;
            ui.horizontal(|ui| {
                let busy = self.checking_update;
                if fx::ghost_button(ui, pal, if busy { "Checking..." } else { "Check for updates" }, Vec2::new(170.0, 34.0), !busy).clicked() {
                    self.recheck_updates();
                }
                match (&self.app_update.clone(), &self.app_update_error.clone()) {
                    (Some(u), _) if u.available => {
                        fx::badge(ui, &format!("Version {} available", u.version), fx::WARN);
                        let updating = self.app_updating.is_some();
                        if fx::primary_button(ui, pal, if updating { "Updating..." } else { "Update app" }, !updating, Vec2::new(130.0, 34.0), self.settings.motion_enabled).clicked() {
                            start_update = true;
                        }
                        if fx::ghost_button(ui, pal, "Open release page", Vec2::new(150.0, 34.0), true).clicked() {
                            tools::open_url(&u.release_url);
                        }
                    }
                    (Some(u), _) => fx::badge(ui, &format!("Up to date ({})", u.version), GOOD),
                    (None, Some(e)) => {
                        ui.label(RichText::new(e).size(12.5).color(DIM));
                    }
                    _ => {}
                }
            });
            if start_update {
                self.start_app_update();
            }
            if let Some((frac, text)) = self.app_updating.clone() {
                ui.add_space(6.0);
                progress_bar(ui, pal, frac, 8.0);
                ui.label(RichText::new(text).size(12.5).color(MUTED));
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Use this tool only for music, audio or video you own, have permission to use, or are legally allowed to download. The app does not bypass DRM, paywalls, logins, private content, age restrictions or geo-blocks. There is no telemetry and no account.").size(12.5).color(DIM));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if fx::ghost_button(ui, pal, "Open data folder", Vec2::new(150.0, 34.0), true).clicked() {
                    tools::reveal(&settings::app_data_dir().to_string_lossy());
                }
                if fx::ghost_button(ui, pal, "Reset settings", Vec2::new(140.0, 34.0), true).clicked() {
                    let first = self.settings.first_run_confirmed;
                    self.settings = Settings::default();
                    self.settings.first_run_confirmed = first;
                    self.folder = self.settings.default_output_folder.clone();
                    self.toast("Settings reset", ToastKind::Info);
                }
            });
        });
    }
}
