//! Drawing helpers: gradients, icons, text, and small custom widgets (chips, switches, sliders).
use super::theme::Theme;
use eframe::egui::{self, epaint, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Response, Rounding, Sense, Shape, Stroke, Ui, Vec2};
use std::f32::consts::PI;

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

pub fn with_alpha(c: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Text at a position; returns the rect it used.
pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32, bold: bool) -> Rect {
    p.text(pos, align, s, if bold { bold_font(size) } else { font(size) }, color)
}

/// Single-line text that is cut with "…" at `max_w`.
pub fn text_fit(p: &Painter, pos: Pos2, s: &str, size: f32, color: Color32, bold: bool, max_w: f32) {
    if max_w < 8.0 {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), if bold { bold_font(size) } else { font(size) }, color);
    job.wrap.max_width = max_w;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = p.layout_job(job);
    p.galley(pos, galley, color);
}

/// Width of a string at a size (for laying out chips, tabs…).
pub fn text_width(p: &Painter, s: &str, size: f32, bold: bool) -> f32 {
    p.layout_no_wrap(s.to_owned(), if bold { bold_font(size) } else { font(size) }, Color32::WHITE).size().x
}

// ------------------------------------------------------------------------- gradients ----
pub fn gradient_circle(p: &Painter, c: Pos2, r: f32, c1: Color32, c2: Color32) {
    let mut mesh = epaint::Mesh::default();
    mesh.colored_vertex(c, lerp(c1, c2, 0.5));
    let n = 40;
    for i in 0..=n {
        let a = i as f32 / n as f32 * 2.0 * PI;
        let pt = Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r);
        let t = ((pt.x - c.x) + (pt.y - c.y)) / (4.0 * r) + 0.5; // diagonal gradient
        mesh.colored_vertex(pt, lerp(c1, c2, t.clamp(0.0, 1.0)));
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

/// Soft radial light (centre colour fades to transparent).
pub fn radial_glow(p: &Painter, c: Pos2, r: f32, color: Color32) {
    let mut mesh = epaint::Mesh::default();
    mesh.colored_vertex(c, color);
    let edge = with_alpha(color, 0);
    let n = 36;
    for i in 0..=n {
        let a = i as f32 / n as f32 * 2.0 * PI;
        mesh.colored_vertex(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r), edge);
        if i > 0 {
            mesh.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    p.add(Shape::mesh(mesh));
}

pub fn gradient_rect_h(p: &Painter, r: Rect, left: Color32, right: Color32) {
    let mut mesh = epaint::Mesh::default();
    mesh.colored_vertex(r.left_top(), left);
    mesh.colored_vertex(r.right_top(), right);
    mesh.colored_vertex(r.right_bottom(), right);
    mesh.colored_vertex(r.left_bottom(), left);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

/// A pill-shaped bar filled with a left→right gradient.
pub fn gradient_pill(p: &Painter, r: Rect, c1: Color32, c2: Color32, round: bool) {
    let h = r.height();
    if !round || r.width() <= h {
        if r.width() > 0.0 {
            gradient_rect_h(p, r, c1, c2);
        }
        return;
    }
    let rad = h / 2.0;
    p.circle_filled(Pos2::new(r.left() + rad, r.center().y), rad, c1);
    p.circle_filled(Pos2::new(r.right() - rad, r.center().y), rad, c2);
    gradient_rect_h(p, Rect::from_min_max(Pos2::new(r.left() + rad, r.top()), Pos2::new(r.right() - rad, r.bottom())), c1, c2);
}

// ---------------------------------------------------------------------------- icons ----
#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    RepeatOne,
    Heart,
    HeartFill,
    Lock,
    Unlock,
    Pin,
    Close,
}

fn tri(p: &Painter, pts: [Pos2; 3], color: Color32) {
    p.add(Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE));
}

pub fn icon(p: &Painter, ic: Icon, c: Pos2, s: f32, color: Color32) {
    let st = Stroke::new((s * 0.09).max(1.4), color);
    match ic {
        Icon::Play => tri(p, [Pos2::new(c.x - s * 0.28, c.y - s * 0.38), Pos2::new(c.x - s * 0.28, c.y + s * 0.38), Pos2::new(c.x + s * 0.42, c.y)], color),
        Icon::Pause => {
            for dx in [-0.2, 0.2] {
                p.rect_filled(Rect::from_center_size(Pos2::new(c.x + s * dx, c.y), Vec2::new(s * 0.2, s * 0.7)), Rounding::same(s * 0.05), color);
            }
        }
        Icon::Next => {
            tri(p, [Pos2::new(c.x - s * 0.34, c.y - s * 0.32), Pos2::new(c.x - s * 0.34, c.y + s * 0.32), Pos2::new(c.x + s * 0.2, c.y)], color);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x + s * 0.34, c.y), Vec2::new(s * 0.12, s * 0.64)), Rounding::same(1.0), color);
        }
        Icon::Prev => {
            tri(p, [Pos2::new(c.x + s * 0.34, c.y - s * 0.32), Pos2::new(c.x + s * 0.34, c.y + s * 0.32), Pos2::new(c.x - s * 0.2, c.y)], color);
            p.rect_filled(Rect::from_center_size(Pos2::new(c.x - s * 0.34, c.y), Vec2::new(s * 0.12, s * 0.64)), Rounding::same(1.0), color);
        }
        Icon::Shuffle => {
            let (l, r, t, b) = (c.x - s * 0.38, c.x + s * 0.3, c.y - s * 0.26, c.y + s * 0.26);
            p.line_segment([Pos2::new(l, t), Pos2::new(r, b)], st);
            p.line_segment([Pos2::new(l, b), Pos2::new(r, t)], st);
            tri(p, [Pos2::new(r + s * 0.1, t), Pos2::new(r - s * 0.1, t - s * 0.12), Pos2::new(r - s * 0.1, t + s * 0.12)], color);
            tri(p, [Pos2::new(r + s * 0.1, b), Pos2::new(r - s * 0.1, b - s * 0.12), Pos2::new(r - s * 0.1, b + s * 0.12)], color);
        }
        Icon::Repeat | Icon::RepeatOne => {
            let r = Rect::from_center_size(c, Vec2::new(s * 0.78, s * 0.5));
            p.rect_stroke(r, Rounding::same(s * 0.2), st);
            tri(p, [Pos2::new(r.right() + s * 0.08, r.top()), Pos2::new(r.right() - s * 0.12, r.top() - s * 0.13), Pos2::new(r.right() - s * 0.12, r.top() + s * 0.13)], color);
            if ic == Icon::RepeatOne {
                text(p, c, Align2::CENTER_CENTER, "1", s * 0.4, color, true);
            }
        }
        Icon::Heart | Icon::HeartFill => {
            let pts: Vec<Pos2> = (0..48)
                .map(|i| {
                    let t = i as f32 / 48.0 * 2.0 * PI;
                    let x = 16.0 * t.sin().powi(3);
                    let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                    Pos2::new(c.x + x * s * 0.026, c.y - y * s * 0.026 + s * 0.04)
                })
                .collect();
            if ic == Icon::HeartFill {
                let mut mesh = epaint::Mesh::default();
                mesh.colored_vertex(Pos2::new(c.x, c.y + s * 0.02), color);
                for (i, pt) in pts.iter().enumerate() {
                    mesh.colored_vertex(*pt, color);
                    if i > 0 {
                        mesh.add_triangle(0, i as u32, i as u32 + 1);
                    }
                }
                mesh.add_triangle(0, pts.len() as u32, 1);
                p.add(Shape::mesh(mesh));
            } else {
                p.add(Shape::closed_line(pts, st));
            }
        }
        Icon::Lock | Icon::Unlock => {
            let open = ic == Icon::Unlock;
            let body = Rect::from_center_size(Pos2::new(c.x, c.y + s * 0.16), Vec2::new(s * 0.56, s * 0.38));
            p.rect_filled(body, Rounding::same(s * 0.06), color);
            let r = s * 0.17;
            // closed: the shackle goes down into the body on both sides; open: lifted, and only the left leg stays attached
            let lift = if open { s * 0.2 } else { s * 0.06 };
            let arc_cy = body.top() - lift;
            let mut pts: Vec<Pos2> = vec![Pos2::new(c.x - r, body.top())];
            for i in 0..=14 {
                let a = PI + i as f32 / 14.0 * PI;
                pts.push(Pos2::new(c.x + a.cos() * r, arc_cy + a.sin() * r));
            }
            if !open {
                pts.push(Pos2::new(c.x + r, body.top()));
            }
            p.add(Shape::line(pts, st));
        }
        Icon::Pin => {
            p.circle_stroke(c, s * 0.26, st);
            p.circle_filled(c, s * 0.1, color);
        }
        Icon::Close => {
            let d = s * 0.28;
            p.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], st);
            p.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], st);
        }
    }
}

/// Round hit-area icon button with hover background.
pub fn icon_button(ui: &Ui, t: &Theme, id: &str, centre: Pos2, size: f32, ic: Icon, color: Color32) -> Response {
    let rect = Rect::from_center_size(centre, Vec2::splat(size));
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    if resp.hovered() {
        ui.painter().circle_filled(centre, size / 2.0, if t.light { Color32::from_black_alpha(26) } else { Color32::from_white_alpha(30) });
    }
    icon(ui.painter(), ic, centre, size * 0.5, color);
    resp
}

/// The big play / pause button in the selected play style.
pub fn play_button(ui: &Ui, t: &Theme, id: &str, centre: Pos2, size: f32, playing: bool) -> Response {
    let p = ui.painter();
    let resp = ui.interact(Rect::from_center_size(centre, Vec2::splat(size)), ui.id().with(id), Sense::click());
    let k = if resp.hovered() { 1.06 } else { 1.0 };
    let r = size / 2.0 * k;
    let mut glyph = Color32::WHITE;
    match t.play_style.as_str() {
        "solid" => {
            p.circle_filled(centre, r, t.accent);
            glyph = t.on_accent();
        }
        "square" => {
            p.rect_filled(Rect::from_center_size(centre, Vec2::splat(r * 2.0)), Rounding::same(r * 0.58), t.accent);
            glyph = t.on_accent();
        }
        "outline" => {
            p.circle_filled(centre, r + 6.0, with_alpha(t.accent, 0x22));
            p.circle_stroke(centre, r - 1.0, Stroke::new(2.0_f32, t.accent));
            glyph = t.accent;
        }
        "ghost" => glyph = t.fg,
        _ => {
            p.circle_filled(centre, r + 7.0, with_alpha(t.accent, 0x30));
            gradient_circle(p, centre, r, t.accent, t.pink);
        }
    }
    icon(p, if playing { Icon::Pause } else { Icon::Play }, centre, size * 0.46, glyph);
    resp
}

// --------------------------------------------------------------------- small widgets ----
/// Rounded chip; the selected one is filled with the accent colour.
pub fn chip(ui: &mut Ui, t: &Theme, label: &str, selected: bool) -> Response {
    let w = text_width(ui.painter(), label, 11.5, false) + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let p = ui.painter();
    let bg = if selected { t.accent } else if resp.hovered() { with_alpha(t.accent, 0x30) } else { t.card };
    p.rect_filled(rect, Rounding::same(13.0), bg);
    if !selected {
        p.rect_stroke(rect, Rounding::same(13.0), Stroke::new(1.0_f32, t.card_border));
    }
    text(p, rect.center(), Align2::CENTER_CENTER, label, 11.5, if selected { t.on_accent() } else { t.fg_dim }, false);
    resp
}

/// iOS-style switch. Returns true when it was clicked (and flips `on`).
pub fn switch(ui: &mut Ui, t: &Theme, on: &mut bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(38.0, 20.0), Sense::hover());
    switch_at(ui, t, rect, on)
}

pub fn switch_at(ui: &mut Ui, t: &Theme, rect: Rect, on: &mut bool) -> bool {
    let resp = ui.interact(rect, ui.id().with(("sw", rect.min.x as i32, rect.min.y as i32)), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(10.0), if *on { t.accent } else { Color32::from_rgba_unmultiplied(0x47, 0x55, 0x69, 0x88) });
    let kx = if *on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    p.circle_filled(Pos2::new(kx, rect.center().y), 7.0, Color32::WHITE);
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

/// Horizontal slider. Returns (value changed, drag finished / clicked).
pub fn slider(ui: &mut Ui, t: &Theme, value: &mut f32, min: f32, max: f32, width: f32) -> (bool, bool) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click_and_drag());
    let mut changed = false;
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let f = ((pos.x - rect.left() - 7.0) / (rect.width() - 14.0)).clamp(0.0, 1.0);
            let v = min + f * (max - min);
            if (v - *value).abs() > f32::EPSILON {
                *value = v;
                changed = true;
            }
        }
    }
    let p = ui.painter();
    let frac = ((*value - min) / (max - min)).clamp(0.0, 1.0);
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width() - 6.0, 4.0));
    p.rect_filled(track, Rounding::same(2.0), Color32::from_rgba_unmultiplied(0x47, 0x55, 0x69, 0x88));
    let kx = rect.left() + 7.0 + frac * (rect.width() - 14.0);
    p.rect_filled(Rect::from_min_max(track.left_top(), Pos2::new(kx, track.bottom())), Rounding::same(2.0), t.accent);
    p.circle_filled(Pos2::new(kx, rect.center().y), 7.0, Color32::WHITE);
    (changed, resp.drag_stopped() || resp.clicked())
}

/// A rounded text-style button.
pub fn pill_button(ui: &mut Ui, t: &Theme, label: &str, primary: bool) -> Response {
    let w = text_width(ui.painter(), label, 12.0, true) + 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    let p = ui.painter();
    let r = Rounding::same(t.control_radius.min(14.0));
    if primary {
        p.rect_filled(rect, r, if resp.hovered() { lerp(t.accent, Color32::WHITE, 0.12) } else { t.accent });
    } else {
        p.rect_filled(rect, r, if resp.hovered() { with_alpha(t.accent, 0x40) } else { t.card });
        p.rect_stroke(rect, r, Stroke::new(1.0_f32, t.card_border));
    }
    text(p, rect.center(), Align2::CENTER_CENTER, label, 12.0, if primary { t.on_accent() } else { t.fg }, true);
    resp
}
