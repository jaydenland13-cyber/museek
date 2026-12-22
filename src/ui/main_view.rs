//! The overlay itself: background, title bar, now-playing card, tabs, footer, edge-resizing and the first-run tour.
use super::draw::*;
use super::theme::Theme;
use super::{MuseekApp, ResizeDrag, Snap, Tab};
use crate::hub::Cmd;
use crate::model::Track;
use crate::settings::Settings;
use crate::sys;
use eframe::egui::{self, Align2, Color32, Context, CursorIcon, Pos2, Rect, Rounding, Sense, Stroke, Ui, Vec2, ViewportCommand};
use std::time::{Duration, Instant};

pub const MIN_W: f32 = 360.0;
pub const MIN_H: f32 = 470.0;

pub fn position_ms(t: &Track, polled_at: Instant) -> u64 {
    let mut p = t.progress_ms;
    if t.playing {
        p += polled_at.elapsed().as_millis() as u64;
    }
    if t.duration_ms > 0 { p.min(t.duration_ms) } else { p }
}

pub fn pretty_key(combo: &str) -> String {
    combo
        .split('+')
        .map(|p| {
            let mut c = p.trim().chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

struct Layout {
    title: Rect,
    np: Rect,
    tabs: Option<Rect>,
    content: Option<Rect>,
    footer: Option<Rect>,
    auto_height: Option<f32>,
}

fn np_height(s: &Settings, t: &Theme) -> f32 {
    let pad_t = if t.compact { 12.0 } else { 18.0 };
    let pad_b = if t.compact { 8.0 } else { 12.0 };
    let art = if t.compact { 64.0 } else { 84.0 };
    let mut h = pad_t + if s.show_art { art } else { 62.0 };
    if s.show_progress {
        h += 14.0 + t.progress_h + if s.show_time_text { 5.0 + 14.0 } else { 0.0 };
    }
    if s.show_controls {
        h += 6.0 + 52.0 + 4.0;
    }
    h + pad_b
}

fn layout(full: Rect, s: &Settings, t: &Theme) -> Layout {
    let th = if t.compact { 32.0 } else { 40.0 };
    let np_h = np_height(s, t);
    let tabs_on = !s.compact_mode && s.show_tabs;
    let footer_on = !s.compact_mode && s.show_footer;
    let footer_h = 30.0;
    let title = Rect::from_min_size(full.min, Vec2::new(full.width(), th));
    let np = Rect::from_min_size(Pos2::new(full.left(), title.bottom()), Vec2::new(full.width(), np_h));
    if !tabs_on {
        let mut total = th + np_h;
        let footer = if footer_on {
            total += footer_h;
            Some(Rect::from_min_size(Pos2::new(full.left(), np.bottom()), Vec2::new(full.width(), footer_h)))
        } else {
            None
        };
        return Layout { title, np, tabs: None, content: None, footer, auto_height: Some(total) };
    }
    let tabs = Rect::from_min_size(Pos2::new(full.left(), np.bottom()), Vec2::new(full.width(), 35.0));
    let footer = if footer_on { Some(Rect::from_min_max(Pos2::new(full.left(), full.bottom() - footer_h), full.right_bottom())) } else { None };
    let content_bottom = footer.map_or(full.bottom() - 6.0, |f| f.top());
    let content = Rect::from_min_max(Pos2::new(full.left() + 16.0, tabs.bottom() + 12.0), Pos2::new(full.right() - 16.0, content_bottom - 8.0));
    Layout { title, np, tabs: Some(tabs), content: Some(content), footer, auto_height: None }
}

impl MuseekApp {
    pub fn draw_main(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap) {
        let full = ui.max_rect();
        let lay = layout(full, s, t);

        // mini view / no tabs: the window sizes itself to the content
        if let Some(h) = lay.auto_height {
            if (full.height() - h).abs() > 1.0 && self.resize.is_none() {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(full.width(), h)));
            }
        }

        let locked = sys::is_locked();
        self.draw_background(ui, t, full);
        self.draw_title(ctx, ui, s, t, lay.title, locked);
        self.draw_now_playing(ctx, ui, s, t, snap, lay.np);
        if let (Some(tabs), Some(content)) = (lay.tabs, lay.content) {
            self.draw_tabs(ui, s, t, tabs, snap.update.is_some());
            self.draw_content(ctx, ui, s, t, snap, content);
        }
        if let Some(f) = lay.footer {
            self.draw_footer(ui, s, t, snap, f);
        }
        if let Some(msg) = &snap.toast {
            let p = ui.painter();
            let w = (text_width(p, msg, 11.5, true) + 28.0).min(full.width() - 40.0);
            let y = full.bottom() - if lay.footer.is_some() { 30.0 } else { 0.0 } - 28.0 - if locked { 26.0 } else { 0.0 };
            let pill = Rect::from_center_size(Pos2::new(full.center().x, y), Vec2::new(w, 26.0));
            p.rect_filled(pill, Rounding::same(13.0), Color32::from_rgba_unmultiplied(0x14, 0x1B, 0x2E, 0xF2));
            p.rect_stroke(pill, Rounding::same(13.0), Stroke::new(1.0_f32, t.accent));
            text_fit(p, Pos2::new(pill.left() + 14.0, pill.center().y - 7.0), msg, 11.5, Color32::WHITE, true, w - 28.0);
        }
        if locked {
            // Click-through does the real work. This invisible shield is the safety net: nothing below the title bar reacts.
            let below = Rect::from_min_max(Pos2::new(full.left(), lay.title.bottom()), full.right_bottom());
            ui.interact(below, ui.id().with("lock-blocker"), Sense::click_and_drag());
            // …and a small, quiet tip at the bottom (no dimming).
            let hk = s.hotkeys.get("toggle_lock").map(|c| pretty_key(c)).unwrap_or_else(|| "the lock hotkey".into());
            let msg = format!("Locked · {hk} to unlock");
            let p = ui.painter();
            let w = text_width(p, &msg, 10.5, false) + 22.0;
            let tip = Rect::from_center_size(Pos2::new(full.center().x, full.bottom() - 15.0), Vec2::new(w, 20.0));
            p.rect_filled(tip, Rounding::same(10.0), Color32::from_rgba_unmultiplied(0, 0, 0, 0x9A));
            text(p, tip.center(), Align2::CENTER_CENTER, &msg, 10.5, Color32::from_gray(0xE2), false);
        } else {
            self.handle_resize(ctx, ui, full, lay.auto_height.is_none());
        }
        self.draw_tour(ui, s, t, full);
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let p = ui.painter();
            p.rect_filled(full, Rounding::same(t.radius), with_alpha(t.accent, 0x30));
            p.rect_stroke(full.shrink(6.0), Rounding::same((t.radius - 4.0).max(4.0)), Stroke::new(2.0_f32, t.accent));
            text(p, full.center(), Align2::CENTER_CENTER, "Drop music or a folder to add it", 14.0, Color32::WHITE, true);
        }
        if self.pending_size.is_none() {
            self.track_geometry(ctx, s, lay.auto_height.is_none());
        }
    }

    fn draw_background(&self, ui: &Ui, t: &Theme, full: Rect) {
        let p = ui.painter();
        let r = Rounding::same(t.radius);
        p.rect_filled(full, r, t.panel);
        if t.glow {
            let c = Pos2::new(full.left() + full.width() * 0.30, full.top() + full.height() * 0.16);
            let corner = ((c.x - full.left()).powi(2) + (c.y - full.top()).powi(2)).sqrt();
            let [gr, gg, gb] = self.glow;
            radial_glow(p, c, (corner * 0.95).min(full.width() * 0.7), Color32::from_rgba_unmultiplied(gr, gg, gb, 0x60));
        }
        if t.border_w > 0.0 {
            p.rect_stroke(full.shrink(t.border_w / 2.0), r, Stroke::new(t.border_w, t.border));
        }
    }

    // ============================================================================= title bar ====
    fn draw_title(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, rect: Rect, locked: bool) {
        let p = ui.painter().clone();
        p.rect_filled(rect, Rounding { nw: t.radius, ne: t.radius, sw: 0.0, se: 0.0 }, t.title_bar);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0_f32, Color32::from_white_alpha(0x1A)));
        let cy = rect.center().y;

        // drag area first, so the buttons on top win the clicks
        let drag_rect = Rect::from_min_max(Pos2::new(rect.left() + 76.0, rect.top()), Pos2::new(rect.right() - 76.0, rect.bottom()));
        let drag = ui.interact(drag_rect, ui.id().with("titledrag"), if locked { Sense::hover() } else { Sense::click_and_drag() });
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            s.compact_mode = !s.compact_mode;
        }

        // traffic-light dots: hide / mini view / full view
        let dot = if t.dot_mono { 5.0 } else { 6.0 };
        let colors = if t.dot_mono {
            [with_alpha(t.fg, 0x99); 3]
        } else {
            [Color32::from_rgb(0xEF, 0x44, 0x44), Color32::from_rgb(0xEA, 0xB3, 0x08), Color32::from_rgb(0x22, 0xC5, 0x5E)]
        };
        for (i, col) in colors.iter().enumerate() {
            let c = Pos2::new(rect.left() + 18.0 + i as f32 * 20.0, cy);
            let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(16.0)), ui.id().with(("dot", i)), Sense::click());
            p.circle_filled(c, if resp.hovered() { dot + 1.0 } else { dot }, with_alpha(*col, 0xCC));
            if resp.clicked() && !locked {
                match i {
                    0 => sys::set_visible(false),
                    1 => s.compact_mode = !s.compact_mode,
                    _ => {
                        s.compact_mode = false;
                        s.show_tabs = true;
                    }
                }
            }
        }

        // brand
        text(&p, Pos2::new(rect.left() + 84.0, cy), Align2::LEFT_CENTER, "♫", 14.0, t.accent, false);
        let bx = rect.left() + 102.0;
        text(&p, Pos2::new(bx, cy), Align2::LEFT_CENTER, "MUSEEK", 11.5, t.fg_dim, true);

        // right side: lock + always-on-top
        let pin = icon_button(ui, t, "pin", Pos2::new(rect.right() - 18.0, cy), 26.0, Icon::Pin, if s.always_on_top { t.accent } else { t.fg_dim });
        if pin.clicked() && !locked {
            s.always_on_top = !s.always_on_top;
        }
        let lock = icon_button(ui, t, "lock", Pos2::new(rect.right() - 46.0, cy), 26.0, if locked { Icon::Lock } else { Icon::Unlock }, if locked { t.accent } else { t.fg_dim });
        if lock.clicked() {
            sys::set_locked(!locked, "title bar lock button");
        }
        lock.on_hover_text(if locked { "Locked (click-through). Unlock with the hotkey or the tray menu" } else { "Lock position (click-through)" });
    }

    // ========================================================================= now playing ====
    fn draw_now_playing(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let p = ui.painter().clone();
        let pad = if t.compact { 16.0 } else { 20.0 };
        let mut y = rect.top() + if t.compact { 12.0 } else { 18.0 };
        let (left, right) = (rect.left() + pad, rect.right() - pad);
        let w = right - left;
        let art_size = if t.compact { 64.0 } else { 84.0 };
        let info_h = if s.show_art { art_size } else { 62.0 };
        let track = snap.track.as_ref();
        let empty_hint = match s.music_source.as_str() {
            "local" => "Open the Player tab and pick a song",
            "spotify" => "Open the Player tab and search for a song",
            _ => "Play something in Apple Music or any player",
        };

        // cover art
        let mut tx = left;
        if s.show_art {
            let art_rect = Rect::from_min_size(Pos2::new(left, y), Vec2::splat(art_size));
            let ar = Rounding::same((t.card_radius + 4.0).min(30.0));
            if let Some(tex) = &self.art_tex {
                let img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), art_rect.size())).rounding(ar).fit_to_exact_size(art_rect.size());
                ui.put(art_rect, img);
            } else {
                p.rect_filled(art_rect, ar, Color32::from_rgba_unmultiplied(0x80, 0x80, 0x80, 0x33));
                text(&p, art_rect.center(), Align2::CENTER_CENTER, "♪", 26.0, t.fg_faint, false);
            }
            p.rect_stroke(art_rect, ar, Stroke::new(1.0_f32, Color32::from_white_alpha(0x33)));
            tx = art_rect.right() + if t.compact { 12.0 } else { 16.0 };
        }

        // title / artist / album, vertically centred next to the cover
        let title_sz = if t.compact { 16.0 } else { 18.0 };
        let artist_sz = if t.compact { 12.5 } else { 13.5 };
        let show_pill = s.show_now_playing_label;
        let show_artist = track.is_none() || (s.show_artist_name && track.map_or(false, |x| !x.artist.is_empty()));
        let show_album = s.show_album && track.map_or(false, |x| !x.album.is_empty());
        let block_h = (if show_pill { 21.0 } else { 0.0 }) + title_sz * 1.3 + (if show_artist { artist_sz * 1.35 } else { 0.0 }) + (if show_album { 17.0 } else { 0.0 });
        let mut ty = y + ((info_h - block_h) / 2.0).max(0.0);
        let heart_room = if s.show_like_button && snap.caps.like { 34.0 } else { 0.0 };
        let text_w = right - tx - heart_room;

        if show_pill {
            let pill = Rect::from_min_size(Pos2::new(tx, ty), Vec2::new(78.0, 16.0));
            p.rect_filled(pill, Rounding::same(8.0), with_alpha(t.cyan, 0x1A));
            p.rect_stroke(pill, Rounding::same(8.0), Stroke::new(1.0_f32, with_alpha(t.cyan, 0x33)));
            text(&p, pill.center(), Align2::CENTER_CENTER, "NOW PLAYING", 8.5, t.cyan, true);
            ty += 21.0;
        }
        let title = track.map_or("Nothing playing", |x| x.title.as_str());
        text_fit(&p, Pos2::new(tx, ty), title, title_sz, t.fg, true, text_w);
        if s.show_like_button && snap.caps.like && track.is_some() {
            let heart = icon_button(ui, t, "like", Pos2::new(right - 12.0, ty + title_sz * 0.65), 28.0, if snap.liked { Icon::HeartFill } else { Icon::Heart }, if snap.liked { t.pink } else { t.fg_dim }).on_hover_text(if snap.liked { "Remove from liked" } else { "Like" });
            if heart.clicked() {
                self.send(Cmd::ToggleLike);
            }
        }
        ty += title_sz * 1.3;
        if show_artist {
            text_fit(&p, Pos2::new(tx, ty), &track.map(|x| x.artist.clone()).unwrap_or_else(|| empty_hint.to_string()), artist_sz, if track.is_some() { t.fg_dim } else { t.fg_faint }, false, text_w);
            ty += artist_sz * 1.35;
        }
        if show_album {
            text_fit(&p, Pos2::new(tx, ty + 2.0), &track.map(|x| x.album.clone()).unwrap_or_default(), 11.5, t.fg_faint, false, text_w);
        }
        y += info_h;

        // progress bar (click or drag to seek)
        if s.show_progress {
            y += 14.0;
            let bar = Rect::from_min_size(Pos2::new(left, y), Vec2::new(w, t.progress_h));
            let (pos, dur) = track.map_or((0, 0), |x| (position_ms(x, snap.polled_at), x.duration_ms));
            let frac = if dur > 0 { (pos as f32 / dur as f32).clamp(0.0, 1.0) } else { 0.0 };
            let rad = if t.progress_round { bar.height() / 2.0 } else { 1.5 };
            p.rect_filled(bar, Rounding::same(rad), Color32::from_rgba_unmultiplied(0x33, 0x41, 0x55, 0x99));
            let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * frac, bar.height()));
            if frac > 0.0 {
                gradient_pill(&p, fill, t.accent, if t.play_style == "gradient" { t.cyan } else { t.accent }, t.progress_round);
            }
            let hit = Rect::from_min_max(Pos2::new(bar.left(), bar.top() - 7.0), Pos2::new(bar.right(), bar.bottom() + 7.0));
            let resp = ui.interact(hit, ui.id().with("progress"), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                p.circle_filled(Pos2::new(fill.right(), bar.center().y), 7.0, Color32::WHITE);
            }
            if (resp.clicked() || resp.drag_stopped()) && dur > 0 && snap.caps.seek {
                if let Some(pt) = resp.interact_pointer_pos() {
                    let f = ((pt.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
                    self.send(Cmd::Seek((f * dur as f32) as u64));
                }
            }
            y += bar.height();
            if s.show_time_text {
                y += 5.0;
                text(&p, Pos2::new(left, y), Align2::LEFT_TOP, &crate::util::fmt_ms(pos), 11.0, t.fg_faint, false);
                text(&p, Pos2::new(right, y), Align2::RIGHT_TOP, &crate::util::fmt_ms(dur), 11.0, t.fg_faint, false);
                y += 14.0;
            }
        }

        // transport controls
        if s.show_controls {
            y += 6.0;
            let cy = y + 26.0;
            let cx = rect.center().x;
            let playing = track.map_or(false, |x| x.playing);
            if icon_button(ui, t, "prev", Pos2::new(cx - 66.0, cy), 40.0, Icon::Prev, t.fg).on_hover_text("Previous").clicked() {
                self.send(Cmd::Prev);
            }
            if play_button(ui, t, "play", Pos2::new(cx, cy), 52.0, playing).on_hover_text(if playing { "Pause" } else { "Play" }).clicked() {
                self.send(Cmd::PlayPause);
            }
            if icon_button(ui, t, "next", Pos2::new(cx + 66.0, cy), 40.0, Icon::Next, t.fg).on_hover_text("Next").clicked() {
                self.send(Cmd::Next);
            }
            if snap.caps.shuffle_repeat {
                if s.show_shuffle_button {
                    let on = track.map_or(false, |x| x.shuffle);
                    if icon_button(ui, t, "shuffle", Pos2::new(left + 14.0, cy), 32.0, Icon::Shuffle, if on { t.accent } else { t.fg_dim }).on_hover_text("Shuffle").clicked() {
                        self.send(Cmd::ToggleShuffle);
                    }
                }
                if s.show_repeat_button {
                    let mode = track.map_or("off", |x| x.repeat.as_str());
                    let ic = if mode == "track" { Icon::RepeatOne } else { Icon::Repeat };
                    if icon_button(ui, t, "repeat", Pos2::new(right - 14.0, cy), 32.0, ic, if mode != "off" { t.accent } else { t.fg_dim }).on_hover_text("Repeat").clicked() {
                        self.send(Cmd::CycleRepeat);
                    }
                }
            }
        }

        // scroll wheel over the card = volume
        if s.wheel_volume && (snap.caps.volume || snap.caps.volume_keys) && ui.rect_contains_pointer(rect) {
            let dy = ctx.input(|i| i.smooth_scroll_delta.y);
            if dy.abs() > 0.5 && self.last_wheel.elapsed() > Duration::from_millis(140) {
                self.send(Cmd::VolumeStep(if dy > 0.0 { 5 } else { -5 }));
                self.last_wheel = Instant::now();
            }
        }
    }

    // ================================================================================ tabs ====
    fn draw_tabs(&mut self, ui: &mut Ui, s: &Settings, t: &Theme, rect: Rect, update_waiting: bool) {
        let p = ui.painter().clone();
        p.rect_filled(rect, 0.0, t.title_bar);
        p.line_segment([rect.left_bottom(), rect.right_bottom()], Stroke::new(1.0_f32, Color32::from_white_alpha(0x1A)));

        let mut tabs = Vec::new();
        if s.music_source == "local" || s.music_source == "spotify" {
            tabs.push((Tab::Player, "Player"));
        }
        tabs.push((Tab::Queue, "Queue"));
        if s.lyrics_enabled {
            tabs.push((Tab::Lyrics, "Lyrics"));
        }
        if s.chatbot_enabled {
            tabs.push((Tab::Chat, "Chat"));
        }
        if s.show_visuals_tab {
            tabs.push((Tab::Visuals, "Visuals"));
        }
        tabs.push((Tab::Customize, "Settings"));
        if !tabs.iter().any(|(tab, _)| *tab == self.tab) {
            self.tab = Tab::Queue;
        }

        let w = rect.width() / tabs.len() as f32;
        for (i, (tab, label)) in tabs.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(rect.left() + i as f32 * w, rect.top()), Vec2::new(w, rect.height()));
            let resp = ui.interact(r, ui.id().with(("tab", i)), Sense::click());
            let sel = self.tab == *tab;
            text(&p, r.center() - Vec2::new(0.0, 1.0), Align2::CENTER_CENTER, label, 11.5, if sel || resp.hovered() { t.fg } else { t.fg_faint }, sel);
            if update_waiting && *tab == Tab::Customize {
                let lw = text_width(&p, label, 11.5, sel);
                p.circle_filled(Pos2::new(r.center().x + lw / 2.0 + 7.0, r.center().y - 6.0), 3.5, t.pink);
            }
            if sel {
                p.rect_filled(Rect::from_min_size(Pos2::new(r.left() + 8.0, r.bottom() - 2.0), Vec2::new(r.width() - 16.0, 2.0)), Rounding::same(1.0), t.accent);
            }
            if resp.clicked() {
                if *tab == Tab::Lyrics && self.tab != Tab::Lyrics {
                    self.send(Cmd::NeedLyrics);
                }
                self.tab = *tab;
            }
        }
    }

    fn draw_content(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        if rect.height() < 40.0 {
            return;
        }
        match self.tab {
            Tab::Player => self.tab_player(ui, s, t, snap, rect),
            Tab::Queue => self.tab_queue(ui, s, t, snap, rect),
            Tab::Lyrics => self.tab_lyrics(ui, s, t, snap, rect),
            Tab::Chat => self.tab_chat(ui, s, t, snap, rect),
            Tab::Visuals => self.tab_visuals(ctx, ui, s, t, snap, rect),
            Tab::Customize => self.tab_customize(ctx, ui, s, t, snap, rect),
        }
    }

    // ============================================================================== footer ====
    fn draw_footer(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let p = ui.painter().clone();
        p.rect_filled(rect, Rounding { nw: 0.0, ne: 0.0, sw: t.radius, se: t.radius }, t.footer);
        p.line_segment([rect.left_top(), rect.right_top()], Stroke::new(1.0_f32, Color32::from_white_alpha(0x1A)));
        let cy = rect.center().y;
        let dot = if snap.connected { Color32::from_rgb(0x34, 0xD3, 0x99) } else { Color32::from_rgb(0xF8, 0x71, 0x71) };
        p.circle_filled(Pos2::new(rect.left() + 20.0, cy), 4.0, dot);
        let msg = snap.status.as_str();
        text_fit(&p, Pos2::new(rect.left() + 32.0, cy - 7.0), msg, 11.0, t.fg_faint, false, rect.width() - 150.0);

        let label = if snap.update.is_some() { "Update available" } else { "Settings" };
        let w = text_width(&p, label, 11.0, false);
        let link = Rect::from_center_size(Pos2::new(rect.right() - 30.0 - w / 2.0, cy), Vec2::new(w + 8.0, 20.0));
        let resp = ui.interact(link, ui.id().with("customize-link"), Sense::click());
        text(&p, link.center(), Align2::CENTER_CENTER, label, 11.0, t.accent, resp.hovered());
        if resp.clicked() {
            self.tab = Tab::Customize;
        }
        let _ = s;
    }

    // ======================================================================== free resizing ====
    /// Invisible grab zones on all four edges and corners (width and height independent, like a normal window).
    fn handle_resize(&mut self, ctx: &Context, ui: &mut Ui, full: Rect, allow_vertical: bool) {
        let e = 6.0;
        let c = 14.0;
        // (zone, left, right, top, bottom, cursor)
        let zones: [(Rect, bool, bool, bool, bool, CursorIcon); 8] = [
            (Rect::from_min_max(Pos2::new(full.right() - e, full.top() + c), Pos2::new(full.right(), full.bottom() - c)), false, true, false, false, CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(Pos2::new(full.left(), full.top() + c), Pos2::new(full.left() + e, full.bottom() - c)), true, false, false, false, CursorIcon::ResizeHorizontal),
            (Rect::from_min_max(Pos2::new(full.left() + c, full.top()), Pos2::new(full.right() - c, full.top() + e)), false, false, true, false, CursorIcon::ResizeVertical),
            (Rect::from_min_max(Pos2::new(full.left() + c, full.bottom() - e), Pos2::new(full.right() - c, full.bottom())), false, false, false, true, CursorIcon::ResizeVertical),
            (Rect::from_min_size(full.left_top(), Vec2::splat(c)), true, false, true, false, CursorIcon::ResizeNwSe),
            (Rect::from_min_size(Pos2::new(full.right() - c, full.top()), Vec2::splat(c)), false, true, true, false, CursorIcon::ResizeNeSw),
            (Rect::from_min_size(Pos2::new(full.left(), full.bottom() - c), Vec2::splat(c)), true, false, false, true, CursorIcon::ResizeNeSw),
            (Rect::from_min_size(Pos2::new(full.right() - c, full.bottom() - c), Vec2::splat(c)), false, true, false, true, CursorIcon::ResizeNwSe),
        ];
        // small triangle hint in the bottom-right corner
        let g = Pos2::new(full.right() - 8.0, full.bottom() - 8.0);
        ui.painter().add(egui::Shape::convex_polygon(vec![g, Pos2::new(g.x - 9.0, g.y), Pos2::new(g.x, g.y - 9.0)], Color32::from_white_alpha(0x55), Stroke::NONE));

        for (i, (zone, l, r, tp, b, cursor)) in zones.iter().enumerate() {
            let (l, r, mut tp, mut b) = (*l, *r, *tp, *b);
            if !allow_vertical {
                tp = false;
                b = false;
                if !l && !r {
                    continue;
                }
            }
            let resp = ui.interact(*zone, ui.id().with(("resize", i)), Sense::drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(*cursor);
            }
            let outer = ctx.input(|inp| inp.viewport().outer_rect);
            let local = ctx.input(|inp| inp.pointer.latest_pos());
            let (Some(outer), Some(local)) = (outer, local) else { continue };
            let ptr = outer.min + local.to_vec2(); // screen position: stable while the window moves under the cursor
            if resp.drag_started() {
                self.resize = Some(ResizeDrag { left: l, right: r, top: tp, bottom: b, start: outer, start_ptr: ptr });
            }
            if resp.dragged() {
                if let Some(d) = &self.resize {
                    let delta = ptr - d.start_ptr;
                    let (mut min, mut max) = (d.start.min, d.start.max);
                    if d.left { min.x = (d.start.min.x + delta.x).min(max.x - MIN_W); }
                    if d.right { max.x = (d.start.max.x + delta.x).max(min.x + MIN_W); }
                    if d.top { min.y = (d.start.min.y + delta.y).min(max.y - MIN_H); }
                    if d.bottom { max.y = (d.start.max.y + delta.y).max(min.y + MIN_H); }
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(min));
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(max - min));
                }
            }
            if resp.drag_stopped() {
                self.resize = None;
            }
        }
    }

    /// Remember where the window is and how big (debounced write happens in the settings store).
    fn track_geometry(&mut self, ctx: &Context, s: &mut Settings, save_height: bool) {
        let (inner, outer) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().outer_rect));
        if let Some(o) = outer {
            let (x, y) = (o.min.x.round() as i32, o.min.y.round() as i32);
            if (x, y) != (s.overlay_x, s.overlay_y) && x > -5000 && y > -5000 {
                s.overlay_x = x;
                s.overlay_y = y;
            }
        }
        if let Some(i) = inner {
            let w = i.width().round() as i32;
            if w != s.overlay_width && w >= MIN_W as i32 {
                s.overlay_width = w;
            }
            if save_height {
                let h = i.height().round() as i32;
                if h != s.overlay_height && h >= MIN_H as i32 {
                    s.overlay_height = h;
                }
            }
        }
    }

    // ================================================================================ tour ====
    fn draw_tour(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, full: Rect) {
        let Some(step) = self.tour else { return };
        let hk = |name: &str| s.hotkeys.get(name).map(|c| pretty_key(c)).unwrap_or_else(|| "(not set)".into());
        let steps: [(&str, String); 5] = [
            ("Welcome to Museek 🎵", "A little glass player that floats above everything.\n\nDrag the title bar to move it, drag any edge or corner to resize it, and double-click the title bar for mini view.".into()),
            ("Playback", "Use the buttons, click the progress bar to jump around, and scroll over the song card to change the volume.\n\nIf Spotify or Apple Music are playing, Museek follows them.".into()),
            ("Tabs", "Up Next, Lyrics, Chat and Visuals live in the tabs below. Customize has looks, colours, accessibility options and your account.".into()),
            ("Shortcuts", format!("Show / hide overlay:   {}\nCommand palette:   {}\nPlay / pause:   {}\nLock position:   {}", hk("toggle_overlay"), hk("command_palette"), hk("play_pause"), hk("toggle_lock"))),
            ("Make it yours", "Open Customize for eight looks with live previews, colours, layout options and more.\n\nYou can replay this tour from Customize → Updates & help.".into()),
        ];
        let p = ui.painter().clone();
        p.rect_filled(full, Rounding::same(t.radius), Color32::from_black_alpha(0xD9));
        let card = Rect::from_center_size(full.center(), Vec2::new((full.width() - 44.0).min(380.0), 230.0));
        p.rect_filled(card, Rounding::same(16.0), t.panel.gamma_multiply(1.0));
        p.rect_filled(card, Rounding::same(16.0), Color32::from_rgb(0x14, 0x1B, 0x2E));
        p.rect_stroke(card, Rounding::same(16.0), Stroke::new(1.0_f32, t.accent));
        let (title, body) = &steps[step.min(4)];
        text(&p, Pos2::new(card.left() + 22.0, card.top() + 20.0), Align2::LEFT_TOP, &format!("STEP {} OF 5", step + 1), 10.5, t.accent, true);
        text(&p, Pos2::new(card.left() + 22.0, card.top() + 38.0), Align2::LEFT_TOP, title, 19.0, Color32::WHITE, true);
        let galley = p.layout(body.clone(), font(12.5), Color32::from_gray(0xCB), card.width() - 44.0);
        p.galley(Pos2::new(card.left() + 22.0, card.top() + 72.0), galley, Color32::from_gray(0xCB));

        let skip = Rect::from_center_size(Pos2::new(card.left() + 50.0, card.bottom() - 26.0), Vec2::new(70.0, 22.0));
        let r = ui.interact(skip, ui.id().with("tour-skip"), Sense::click());
        text(&p, skip.center(), Align2::CENTER_CENTER, "Skip tour", 11.5, t.fg_faint, r.hovered());
        let next_rect = Rect::from_center_size(Pos2::new(card.right() - 60.0, card.bottom() - 26.0), Vec2::new(86.0, 30.0));
        let n = ui.interact(next_rect, ui.id().with("tour-next"), Sense::click());
        p.rect_filled(next_rect, Rounding::same(12.0), if n.hovered() { lerp(t.accent, Color32::WHITE, 0.15) } else { t.accent });
        text(&p, next_rect.center(), Align2::CENTER_CENTER, if step >= 4 { "Done" } else { "Next" }, 12.5, t.on_accent(), true);
        if n.clicked() {
            self.tour = if step >= 4 { None } else { Some(step + 1) };
            if step >= 4 {
                s.tour_done = true;
            }
        }
        if r.clicked() {
            self.tour = None;
            s.tour_done = true;
        }
    }
}
