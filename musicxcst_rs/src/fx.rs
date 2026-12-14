//! Custom-painted visuals: aurora background, progress ring, equalizer, confetti, icons and
//! the animated widgets the pages are built from.

use eframe::egui::{
    self, epaint::Mesh, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::f32::consts::{PI, TAU};

// ------------------------------------------------------------------ palette

pub const BG: Color32 = Color32::from_rgb(17, 18, 20);
pub const SIDE: Color32 = Color32::from_rgb(22, 23, 26);
pub const CARD: Color32 = Color32::from_rgb(28, 29, 33);
pub const CARD_HI: Color32 = Color32::from_rgb(37, 38, 43);
pub const FIELD: Color32 = Color32::from_rgb(21, 22, 25);
pub const BORDER: Color32 = Color32::from_rgb(52, 54, 60);
pub const TEXT: Color32 = Color32::from_rgb(241, 242, 245);
pub const MUTED: Color32 = Color32::from_rgb(158, 161, 170);
pub const DIM: Color32 = Color32::from_rgb(108, 111, 121);
pub const GOOD: Color32 = Color32::from_rgb(57, 224, 117);
pub const BAD: Color32 = Color32::from_rgb(255, 92, 98);
pub const WARN: Color32 = Color32::from_rgb(255, 184, 77);
pub const ON_ACCENT: Color32 = Color32::from_rgb(4, 14, 18);

/// Two accent colours the whole UI is tinted with.
#[derive(Clone, Copy)]
pub struct Pal {
    pub a: Color32,
    pub b: Color32,
}

impl Pal {
    pub fn new(hex: &str, time: f32, rainbow: bool) -> Self {
        if rainbow {
            let h = (time * 0.045).fract();
            return Self { a: hsv(h, 0.62, 1.0), b: hsv((h + 0.16).fract(), 0.7, 1.0) };
        }
        let [r, g, bl] = crate::settings::parse_hex(hex).unwrap_or([0x56, 0xf0, 0xff]);
        // Pure, fully saturated picks look harsh on dark gray; ease them toward a modern, softer tone.
        let hs = egui::ecolor::Hsva::from(Color32::from_rgb(r, g, bl));
        let s = hs.s.min(0.74);
        let v = hs.v.max(0.96);
        let a: Color32 = egui::ecolor::Hsva::new(hs.h, s, v, 1.0).into();
        let b = egui::ecolor::Hsva::new((hs.h + 0.06).fract(), (s * 0.85).min(1.0), v, 1.0).into();
        Self { a, b }
    }

    /// Accent blended along the gradient, t in 0..=1.
    /// Readable text colour on top of the accent gradient.
    pub fn on(&self) -> Color32 {
        let l = |c: Color32| 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
        if (l(self.a) + l(self.b)) / 2.0 > 165.0 { ON_ACCENT } else { Color32::WHITE }
    }

    pub fn at(&self, t: f32) -> Color32 {
        mix(self.a, self.b, t)
    }
}

pub fn hsv(h: f32, s: f32, v: f32) -> Color32 {
    egui::ecolor::Hsva::new(h, s, v, 1.0).into()
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn heading(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(bold(size)).color(color)
}

/// Deterministic pseudo-random number in 0..1 for particle i.
fn hash01(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B1).wrapping_add(salt.wrapping_mul(0x85EB_CA6B));
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFF) as f32 / 65535.0
}

// ------------------------------------------------------------------ painting primitives

/// Soft radial light: `color` at the centre fading to transparent at `radius`.
pub fn glow(p: &Painter, center: Pos2, radius: f32, color: Color32) {
    const SEGS: usize = 36;
    const RINGS: [(f32, f32); 4] = [(0.0, 1.0), (0.35, 0.42), (0.68, 0.12), (1.0, 0.0)];
    let mut mesh = Mesh::default();
    for (frac, a) in RINGS {
        let c = alpha(color, a);
        if frac == 0.0 {
            mesh.colored_vertex(center, c);
            continue;
        }
        for i in 0..SEGS {
            let ang = i as f32 / SEGS as f32 * TAU;
            mesh.colored_vertex(center + Vec2::angled(ang) * radius * frac, c);
        }
    }
    let ring = |r: usize, i: usize| (1 + (r - 1) * SEGS + i % SEGS) as u32;
    for i in 0..SEGS {
        mesh.add_triangle(0, ring(1, i), ring(1, i + 1));
    }
    for r in 1..RINGS.len() - 1 {
        for i in 0..SEGS {
            mesh.add_triangle(ring(r, i), ring(r + 1, i), ring(r + 1, i + 1));
            mesh.add_triangle(ring(r, i), ring(r + 1, i + 1), ring(r, i + 1));
        }
    }
    p.add(Shape::mesh(mesh));
}

/// Horizontal gradient bar with rounded (stadium) ends.
pub fn gradient_pill(p: &Painter, rect: Rect, left: Color32, right: Color32) {
    let r = rect.height() / 2.0;
    if rect.width() <= rect.height() {
        p.circle_filled(rect.center(), rect.width().min(rect.height()) / 2.0, left);
        return;
    }
    p.circle_filled(Pos2::new(rect.left() + r, rect.center().y), r, left);
    p.circle_filled(Pos2::new(rect.right() - r, rect.center().y), r, right);
    let inner = Rect::from_min_max(Pos2::new(rect.left() + r, rect.top()), Pos2::new(rect.right() - r, rect.bottom()));
    let mut m = Mesh::default();
    m.colored_vertex(inner.left_top(), left);
    m.colored_vertex(inner.left_bottom(), left);
    m.colored_vertex(inner.right_top(), right);
    m.colored_vertex(inner.right_bottom(), right);
    m.add_triangle(0, 1, 2);
    m.add_triangle(1, 3, 2);
    p.add(Shape::mesh(m));
}

/// The slowly drifting colour clouds behind everything.
pub fn aurora(p: &Painter, rect: Rect, t: f32, pal: Pal, intensity: f32) {
    let w = rect.width();
    let h = rect.height();
    let blobs: [(f32, f32, f32, f32, f32, f32); 4] = [
        (0.18, 0.12, 0.26, 0.00, 0.55, 0.10),
        (0.82, 0.22, 0.31, 1.70, 0.60, 0.075),
        (0.55, 0.92, 0.22, 3.10, 0.80, 0.06),
        (0.05, 0.75, 0.37, 4.60, 0.45, 0.05),
    ];
    let p = p.with_clip_rect(rect);
    for (i, (bx, by, speed, phase, size, strength)) in blobs.iter().enumerate() {
        let x = rect.left() + w * (bx + 0.09 * (t * speed + phase).sin());
        let y = rect.top() + h * (by + 0.08 * (t * speed * 0.8 + phase * 1.3).cos());
        let color = if i % 2 == 0 { pal.a } else { pal.b };
        glow(&p, Pos2::new(x, y), w.max(h) * size, alpha(color, strength * intensity));
    }
}

/// A circular progress ring with a gradient arc. `frac` is 0..=1.
pub fn ring(p: &Painter, center: Pos2, radius: f32, width: f32, frac: f32, pal: Pal, track: Color32, done: bool) {
    let steps = 90;
    p.circle_stroke(center, radius, Stroke::new(width, track));
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.001 {
        return;
    }
    let start = -PI / 2.0;
    let n = ((steps as f32 * frac).ceil() as usize).max(2);
    let point = |i: usize| {
        let a = start + TAU * frac * (i as f32 / n as f32);
        center + Vec2::angled(a) * radius
    };
    for i in 0..n {
        let t = i as f32 / n as f32;
        let c = if done { mix(GOOD, Color32::from_rgb(150, 255, 190), t) } else { pal.at(t) };
        p.add(Shape::line_segment([point(i), point(i + 1)], Stroke::new(width, c)));
        p.circle_filled(point(i), width / 2.0, c);
    }
    let end = if done { Color32::from_rgb(150, 255, 190) } else { pal.b };
    p.circle_filled(point(n), width / 2.0, end);
}

/// Animated equalizer bars; `energy` 0..=1 scales how lively they are.
pub fn equalizer(p: &Painter, rect: Rect, t: f32, energy: f32, pal: Pal, bars: usize) {
    let gap = 3.0;
    let bw = ((rect.width() - gap * (bars as f32 - 1.0)) / bars as f32).max(1.0);
    for i in 0..bars {
        let k = i as f32;
        let a = (t * (1.6 + 0.37 * (k % 5.0)) + k * 0.9).sin() * (t * (0.9 + 0.21 * (k % 3.0)) + k * 1.7).cos();
        let level = 0.12 + 0.88 * (a.abs() * 0.6 + 0.4 * hash01(i as u32, 3));
        let level = 0.08 + (level - 0.08) * energy;
        let h = rect.height() * level;
        let x = rect.left() + i as f32 * (bw + gap);
        let bar = Rect::from_min_max(Pos2::new(x, rect.bottom() - h), Pos2::new(x + bw, rect.bottom()));
        let c = pal.at(i as f32 / bars as f32);
        p.rect_filled(bar, CornerRadius::same((bw / 2.0) as u8), alpha(c, 0.35 + 0.5 * energy));
    }
}

/// Confetti burst. `age` is seconds since the burst started.
pub fn burst(p: &Painter, center: Pos2, age: f32, pal: Pal) {
    let life = 1.7;
    if !(0.0..life).contains(&age) {
        return;
    }
    let k = age / life;
    for i in 0..46u32 {
        let angle = hash01(i, 1) * TAU;
        let speed = 90.0 + hash01(i, 2) * 220.0;
        let drift = ease_out(k);
        let gravity = 140.0 * k * k;
        let pos = center + Vec2::angled(angle) * speed * drift + Vec2::new(0.0, gravity);
        let color = match i % 4 {
            0 => pal.a,
            1 => pal.b,
            2 => GOOD,
            _ => Color32::WHITE,
        };
        let fade = (1.0 - k).powf(0.8);
        let size = 2.0 + hash01(i, 4) * 3.2;
        if i % 3 == 0 {
            let r = Rect::from_center_size(pos, Vec2::new(size * 2.0, size));
            p.rect_filled(r, CornerRadius::same(1), alpha(color, fade));
        } else {
            p.circle_filled(pos, size * (1.0 - 0.4 * k), alpha(color, fade));
        }
    }
    // A single expanding shock ring.
    let rk = ease_out((age / 0.7).min(1.0));
    p.circle_stroke(center, 40.0 + 160.0 * rk, Stroke::new(2.0, alpha(GOOD, (1.0 - rk) * 0.6)));
}

// ------------------------------------------------------------------ icons

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Download,
    History,
    Settings,
    Folder,
    Copy,
    Close,
    Check,
    Trash,
    Open,
    Retry,
    Bolt,
    Terminal,
    Back,
    Forward,
    Home,
    Search,
    Plus,
    Minus,
    Info,
    Globe,
}

pub fn icon(p: &Painter, kind: Icon, c: Pos2, s: f32, color: Color32) {
    let st = Stroke::new((s * 0.2).max(1.6), color);
    let pt = |x: f32, y: f32| c + Vec2::new(x * s, y * s);
    // Round caps so strokes look drawn, not cut.
    let cap = st.width / 2.0;
    let line = |a: Pos2, b: Pos2| {
        p.add(Shape::line_segment([a, b], st));
        p.circle_filled(a, cap, color);
        p.circle_filled(b, cap, color);
    };
    let poly = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts.clone(), st));
        for q in pts {
            p.circle_filled(q, cap, color);
        }
    };
    match kind {
        Icon::Download => {
            line(pt(0.0, -0.8), pt(0.0, 0.3));
            poly(vec![pt(-0.55, -0.25), pt(0.0, 0.35), pt(0.55, -0.25)]);
            line(pt(-0.8, 0.8), pt(0.8, 0.8));
        }
        Icon::History => {
            p.circle_stroke(c, s * 0.85, st);
            line(c, pt(0.0, -0.5));
            line(c, pt(0.4, 0.25));
        }
        Icon::Settings => {
            for (y, knob) in [(-0.55, -0.35), (0.0, 0.4), (0.55, -0.1)] {
                line(pt(-0.85, y), pt(0.85, y));
                p.circle_filled(pt(knob, y), s * 0.2, color);
            }
        }
        Icon::Folder => {
            p.add(Shape::closed_line(
                vec![pt(-0.85, -0.5), pt(-0.3, -0.5), pt(-0.05, -0.2), pt(0.85, -0.2), pt(0.85, 0.6), pt(-0.85, 0.6)],
                st,
            ));
        }
        Icon::Copy => {
            p.rect_stroke(Rect::from_min_max(pt(-0.2, -0.85), pt(0.8, 0.25)), CornerRadius::same(2), st, StrokeKind::Middle);
            p.rect_stroke(Rect::from_min_max(pt(-0.8, -0.25), pt(0.2, 0.85)), CornerRadius::same(2), st, StrokeKind::Middle);
        }
        Icon::Close => {
            line(pt(-0.6, -0.6), pt(0.6, 0.6));
            line(pt(0.6, -0.6), pt(-0.6, 0.6));
        }
        Icon::Check => {
            poly(vec![pt(-0.7, 0.05), pt(-0.2, 0.55), pt(0.75, -0.5)]);
        }
        Icon::Trash => {
            line(pt(-0.75, -0.5), pt(0.75, -0.5));
            line(pt(-0.25, -0.5), pt(-0.25, -0.75));
            line(pt(0.25, -0.5), pt(0.25, -0.75));
            line(pt(-0.25, -0.75), pt(0.25, -0.75));
            poly(vec![pt(-0.55, -0.5), pt(-0.45, 0.8), pt(0.45, 0.8), pt(0.55, -0.5)]);
        }
        Icon::Open => {
            line(pt(-0.6, 0.6), pt(0.6, -0.6));
            poly(vec![pt(-0.05, -0.65), pt(0.65, -0.65), pt(0.65, 0.05)]);
        }
        Icon::Retry => {
            let mut pts = Vec::new();
            for i in 0..=18 {
                let a = -PI * 0.15 + (i as f32 / 18.0) * PI * 1.55;
                pts.push(c + Vec2::angled(a) * s * 0.75);
            }
            poly(pts);
            poly(vec![pt(0.55, -0.85), pt(0.75, -0.3), pt(0.2, -0.4)]);
        }
        Icon::Bolt => {
            p.add(Shape::convex_polygon(
                vec![pt(0.15, -0.9), pt(-0.55, 0.15), pt(-0.05, 0.15), pt(-0.2, 0.9), pt(0.55, -0.2), pt(0.05, -0.2)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Back => {
            poly(vec![pt(0.35, -0.7), pt(-0.35, 0.0), pt(0.35, 0.7)]);
        }
        Icon::Forward => {
            poly(vec![pt(-0.35, -0.7), pt(0.35, 0.0), pt(-0.35, 0.7)]);
        }
        Icon::Home => {
            poly(vec![pt(-0.9, 0.0), pt(0.0, -0.8), pt(0.9, 0.0)]);
            poly(vec![pt(-0.6, -0.15), pt(-0.6, 0.8), pt(0.6, 0.8), pt(0.6, -0.15)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(-0.15, -0.15), s * 0.6, st);
            line(pt(0.3, 0.3), pt(0.85, 0.85));
        }
        Icon::Plus => {
            line(pt(-0.7, 0.0), pt(0.7, 0.0));
            line(pt(0.0, -0.7), pt(0.0, 0.7));
        }
        Icon::Minus => {
            line(pt(-0.7, 0.0), pt(0.7, 0.0));
        }
        Icon::Info => {
            p.circle_stroke(c, s * 0.85, st);
            line(pt(0.0, -0.1), pt(0.0, 0.45));
            p.circle_filled(pt(0.0, -0.42), s * 0.1, color);
        }
        Icon::Globe => {
            p.circle_stroke(c, s * 0.85, st);
            line(pt(-0.85, 0.0), pt(0.85, 0.0));
            let mut pts = Vec::new();
            for i in 0..=16 {
                let a = -PI / 2.0 + i as f32 / 16.0 * PI;
                pts.push(c + Vec2::new(a.cos() * 0.4 * s, a.sin() * 0.85 * s));
            }
            poly(pts);
        }
        Icon::Terminal => {
            p.rect_stroke(Rect::from_min_max(pt(-0.9, -0.7), pt(0.9, 0.7)), CornerRadius::same(2), st, StrokeKind::Middle);
            poly(vec![pt(-0.5, -0.25), pt(-0.15, 0.0), pt(-0.5, 0.25)]);
            line(pt(0.0, 0.3), pt(0.45, 0.3));
        }
    }
}

/// The MusicXCST mark, drawn to match assets/icon.svg: gray tile, red rounded play-arrow, white download arrow.
pub fn logo(p: &Painter, center: Pos2, size: f32, _pal: Pal, t: f32, glow_amount: f32) {
    let red = Color32::from_rgb(255, 61, 84);
    if glow_amount > 0.0 {
        glow(p, center, size * 1.1, alpha(red, 0.22 * glow_amount));
    }
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let radius = CornerRadius::same((size * 0.225) as u8);
    p.rect_filled(rect, radius, Color32::from_rgb(38, 39, 44));
    // Darker lower half gives the tile its gentle vertical gradient.
    let lower = Rect::from_min_max(Pos2::new(rect.left(), rect.center().y), rect.right_bottom());
    p.with_clip_rect(lower).rect_filled(rect, radius, Color32::from_rgba_unmultiplied(0, 0, 0, 60));
    p.rect_stroke(rect, radius, Stroke::new(1.0, Color32::from_white_alpha(28)), StrokeKind::Inside);
    glow(&p.with_clip_rect(rect), rect.left_top() + Vec2::new(0.53, 0.5) * size, size * 0.42, alpha(red, 0.30));
    let s = size / 256.0;
    let at = |x: f32, y: f32| rect.left_top() + Vec2::new((x - 8.0) * s * (256.0 / 240.0), (y - 8.0) * s * (256.0 / 240.0));
    let pulse = 1.0 + 0.02 * (t * 2.2).sin();
    let mid = at(130.0, 128.0);
    let tri: Vec<Pos2> = [at(96.0, 66.0), at(198.0, 128.0), at(96.0, 190.0)].into_iter().map(|q| mid + (q - mid) * pulse).collect();
    let round = size * 0.078;
    p.add(Shape::convex_polygon(tri.clone(), red, Stroke::NONE));
    for i in 0..3 {
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        p.line_segment([a, b], Stroke::new(round * 2.0, red));
        p.circle_filled(a, round, red);
    }
    let w = Stroke::new(size * 0.05, Color32::WHITE);
    let cap = size * 0.025;
    let seg = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts.clone(), w));
        p.circle_filled(pts[0], cap, Color32::WHITE);
        p.circle_filled(*pts.last().unwrap(), cap, Color32::WHITE);
    };
    seg(vec![at(122.0, 100.0), at(122.0, 141.0)]);
    seg(vec![at(102.0, 122.0), at(122.0, 142.0), at(142.0, 122.0)]);
    seg(vec![at(102.0, 160.0), at(142.0, 160.0)]);
}

// ------------------------------------------------------------------ widgets

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .stroke(Stroke::new(1.0, BORDER))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn label_small(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text.to_uppercase()).font(bold(11.0)).color(DIM));
}

/// Gradient pill button; the main call to action.
pub fn primary_button(ui: &mut Ui, pal: Pal, text: &str, enabled: bool, size: Vec2, motion: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let id = resp.id;
    let hover = ui.ctx().animate_bool_with_time(id.with("h"), resp.hovered() && enabled, 0.15);
    let press = ui.ctx().animate_bool_with_time(id.with("p"), resp.is_pointer_button_down_on() && enabled, 0.08);
    let p = ui.painter();
    let shrink = press * 1.5;
    let body = rect.shrink2(Vec2::new(shrink * 2.0, shrink));
    if enabled {
        glow(p, body.center(), body.width() * (0.55 + 0.15 * hover), alpha(pal.a, 0.16 + 0.22 * hover));
        gradient_pill(p, body, pal.a, pal.b);
        if motion {
            let t = ui.input(|i| i.time) as f32;
            let sweep = ((t * 0.45 + id.value() as f32 * 0.001).fract() * 1.8 - 0.4).clamp(-0.2, 1.4);
            let x = body.left() + body.width() * sweep;
            let band = Rect::from_min_max(Pos2::new(x - 26.0, body.top() + 2.0), Pos2::new(x + 26.0, body.bottom() - 2.0));
            let clip = p.with_clip_rect(body.shrink(1.0));
            let mut m = Mesh::default();
            let w = Color32::from_white_alpha(46);
            let z = Color32::TRANSPARENT;
            m.colored_vertex(band.left_top(), z);
            m.colored_vertex(band.left_bottom(), z);
            m.colored_vertex(Pos2::new(band.center().x, band.top()), w);
            m.colored_vertex(Pos2::new(band.center().x, band.bottom()), w);
            m.colored_vertex(band.right_top(), z);
            m.colored_vertex(band.right_bottom(), z);
            m.add_triangle(0, 1, 2);
            m.add_triangle(1, 3, 2);
            m.add_triangle(2, 3, 4);
            m.add_triangle(3, 5, 4);
            clip.add(Shape::mesh(m));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    } else {
        gradient_pill(p, body, Color32::from_rgb(44, 45, 50), Color32::from_rgb(44, 45, 50));
    }
    p.text(body.center(), Align2::CENTER_CENTER, text, bold(15.0), if enabled { pal.on() } else { DIM });
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

pub fn ghost_button(ui: &mut Ui, pal: Pal, text: &str, size: Vec2, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.12);
    let p = ui.painter();
    let r = CornerRadius::same(((size.y / 2.0) as u8).min(20));
    p.rect_filled(rect, r, mix(Color32::TRANSPARENT, alpha(pal.a, 0.1), h));
    p.rect_stroke(rect, r, Stroke::new(1.0, mix(BORDER, alpha(pal.a, 0.7), h)), StrokeKind::Inside);
    let col = if enabled { mix(TEXT, pal.a, h) } else { DIM };
    p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.5), col);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

pub fn icon_button(ui: &mut Ui, pal: Pal, kind: Icon, tip: &str, danger: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let h = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let base = if danger { BAD } else { pal.a };
    ui.painter().rect_filled(rect, CornerRadius::same(9), alpha(base, 0.14 * h));
    icon(ui.painter(), kind, rect.center(), 7.5, mix(MUTED, base, h));
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pills with a sliding highlight. Returns the newly picked index.
pub fn segmented(ui: &mut Ui, pal: Pal, id: &str, options: &[&str], selected: usize, width: f32) -> Option<usize> {
    let h = 40.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), FIELD);
    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let seg = (rect.width() - 8.0) / options.len() as f32;
    let pos = ui.ctx().animate_value_with_time(egui::Id::new(("seg", id)), selected as f32, 0.24);
    let pill = Rect::from_min_size(Pos2::new(rect.left() + 4.0 + seg * pos, rect.top() + 4.0), Vec2::new(seg, h - 8.0));
    p.rect_filled(pill, CornerRadius::same(9), alpha(pal.a, 0.16));
    p.rect_stroke(pill, CornerRadius::same(9), Stroke::new(1.0, alpha(pal.a, 0.6)), StrokeKind::Inside);
    let mut picked = None;
    for (i, label) in options.iter().enumerate() {
        let cell = Rect::from_min_size(Pos2::new(rect.left() + 4.0 + seg * i as f32, rect.top() + 4.0), Vec2::new(seg, h - 8.0));
        let r = ui.interact(cell, egui::Id::new(("segcell", id, i)), Sense::click());
        let lit = 1.0 - (pos - i as f32).abs().min(1.0);
        let hov = ui.ctx().animate_bool_with_time(egui::Id::new(("segh", id, i)), r.hovered(), 0.12);
        ui.painter().text(
            cell.center(),
            Align2::CENTER_CENTER,
            *label,
            if lit > 0.5 { bold(14.0) } else { FontId::proportional(14.0) },
            mix(mix(MUTED, TEXT, hov * 0.7), pal.a, lit),
        );
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            picked = Some(i);
        }
    }
    picked
}

pub fn chip(ui: &mut Ui, pal: Pal, text: &str, selected: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(13.5), TEXT);
    let size = Vec2::new(galley.size().x + 26.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let sel = ui.ctx().animate_bool_with_time(resp.id.with("s"), selected, 0.18);
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let p = ui.painter();
    let r = CornerRadius::same(15);
    p.rect_filled(rect, r, mix(mix(FIELD, CARD_HI, hov), alpha(pal.a, 0.18), sel));
    p.rect_stroke(rect, r, Stroke::new(1.0, mix(mix(BORDER, alpha(pal.a, 0.5), hov), pal.a, sel)), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.5), mix(mix(MUTED, TEXT, hov), pal.a, sel));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small coloured badge.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(alpha(color, 0.14))
        .corner_radius(CornerRadius::same(255))
        .inner_margin(Margin::symmetric(10, 3))
        .stroke(Stroke::new(1.0, alpha(color, 0.35)))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(bold(12.0)).color(color));
        });
}

/// Switch with a sliding knob.
pub fn toggle(ui: &mut Ui, pal: Pal, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(42.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id.with("t"), *on, 0.18);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), mix(Color32::from_rgb(52, 54, 60), alpha(pal.a, 0.55), t));
    p.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, mix(BORDER, pal.a, t)), StrokeKind::Inside);
    let x = rect.left() + 12.0 + 18.0 * t;
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, mix(MUTED, Color32::WHITE, t));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Rounded text-field frame whose border glows while focused.
pub fn field<R>(ui: &mut Ui, pal: Pal, focused: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.next_auto_id();
    let t = ui.ctx().animate_bool_with_time(id.with("f"), focused, 0.2);
    let out = Frame::new()
        .fill(FIELD)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 9))
        .stroke(Stroke::new(1.0 + t, mix(BORDER, pal.a, t)))
        .show(ui, add);
    if t > 0.01 {
        let r = out.response.rect.expand(3.0);
        ui.painter().rect_stroke(r, CornerRadius::same(15), Stroke::new(2.0, alpha(pal.a, 0.16 * t)), StrokeKind::Outside);
    }
    out.inner
}

/// Moving highlight for skeleton placeholders.
pub fn shimmer_block(ui: &mut Ui, size: Vec2, pal: Pal) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let p = ui.painter();
    let r = CornerRadius::same(8);
    p.rect_filled(rect, r, Color32::from_rgb(36, 37, 42));
    let x = rect.left() + (t * 0.9).fract() * (rect.width() + 120.0) - 60.0;
    let clip = p.with_clip_rect(rect);
    glow(&clip, Pos2::new(x, rect.center().y), 70.0 + rect.height(), alpha(pal.a, 0.08));
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
}

/// Two arcs spinning around a point.
pub fn spinner(p: &Painter, center: Pos2, radius: f32, t: f32, color: Color32) {
    for k in 0..2 {
        let base = t * 4.2 + k as f32 * PI;
        let pts: Vec<Pos2> = (0..=14).map(|i| center + Vec2::angled(base + i as f32 / 14.0 * 1.7) * radius).collect();
        p.add(Shape::line(pts, Stroke::new(2.0, alpha(color, 1.0 - 0.45 * k as f32))));
    }
}

pub fn dot(ui: &mut Ui, color: Color32, pulse: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    if pulse {
        let t = ui.input(|i| i.time) as f32;
        let k = 0.5 + 0.5 * (t * 4.0).sin();
        ui.painter().circle_filled(rect.center(), 4.0 + 3.0 * k, alpha(color, 0.25 * (1.0 - k)));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    ui.painter().circle_filled(rect.center(), 4.0, color);
}
