//! The welcome screen (its own window). First run: connect your music → choose a look → finishing touches.
//! Later starts: a short "Welcome back" screen that continues by itself after 3 seconds once you're signed in.
use super::customize::look_preview;
use super::draw::*;
use super::{MuseekApp, Snap, Tab};
use crate::hub::Cmd;
use crate::settings::Settings;
use crate::{looks, sys, updater};
use eframe::egui::{self, Align2, Color32, Context, Pos2, Rect, Rounding, Sense, Stroke, TextEdit, Ui, Vec2};
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);
const PURPLE: Color32 = Color32::from_rgb(0x8B, 0x5C, 0xF6);
const PINK: Color32 = Color32::from_rgb(0xEC, 0x48, 0x99);
const CYAN: Color32 = Color32::from_rgb(0x06, 0xB6, 0xD4);
const DIM: Color32 = Color32::from_rgba_premultiplied(0xB3, 0xB3, 0xB3, 0xB3);

pub struct Welcome {
    pub first_run: bool,
    pub page: usize,
    pub source: String,
    pub client_id: String,
    pub gemini: String,
    pub ready_since: Option<Instant>,
    pub auto_stopped: bool,
    pub native_confirm: bool,
}

impl Welcome {
    pub fn new(first_run: bool, s: &Settings) -> Self {
        Welcome {
            first_run,
            page: 0,
            source: if s.music_source == "windows" { "windows".into() } else { "spotify".into() },
            client_id: s.spotify_client_id.clone(),
            gemini: String::new(),
            ready_since: None,
            auto_stopped: false,
            native_confirm: false,
        }
    }
}

/// Rounded painted button; returns true when clicked.
pub(super) fn button(ui: &mut Ui, rect: Rect, label: &str, primary: bool, id: &str) -> bool {
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    let p = ui.painter();
    if primary {
        let c = if resp.hovered() { lerp(PURPLE, PINK, 0.65) } else { lerp(PURPLE, PINK, 0.4) };
        gradient_rect_h(p, rect.shrink(0.5), PURPLE, PINK);
        p.rect_filled(rect, Rounding::same(12.0), with_alpha(c, 0x55));
        p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 0x30)));
    } else {
        p.rect_filled(rect, Rounding::same(12.0), if resp.hovered() { Color32::from_white_alpha(0x2A) } else { Color32::from_white_alpha(0x1A) });
        p.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0_f32, Color32::from_white_alpha(0x33)));
    }
    text(p, rect.center(), Align2::CENTER_CENTER, label, 13.0, Color32::WHITE, true);
    resp.clicked()
}

fn link(ui: &mut Ui, pos: Pos2, label: &str, color: Color32, id: &str) -> bool {
    let w = text_width(ui.painter(), label, 12.0, false);
    let rect = Rect::from_min_size(pos, Vec2::new(w, 18.0));
    let resp = ui.interact(rect, ui.id().with(id), Sense::click());
    text(ui.painter(), pos, Align2::LEFT_TOP, label, 12.0, if resp.hovered() { Color32::WHITE } else { color }, false);
    resp.clicked()
}

fn paragraph(ui: &Ui, pos: Pos2, msg: &str, size: f32, color: Color32, width: f32) -> f32 {
    let galley = ui.painter().layout(msg.to_owned(), font(size), color, width);
    let h = galley.size().y;
    ui.painter().galley(pos, galley, color);
    h
}

pub(super) fn brand(ui: &Ui, rect: Rect) {
    let p = ui.painter();
    gradient_rect_h(p, rect, Color32::from_rgb(0x5B, 0x21, 0xB6), Color32::from_rgb(0xBE, 0x18, 0x5D));
    let c = Pos2::new(rect.left() + 66.0, rect.top() + 72.0);
    p.circle_filled(c, 32.0, Color32::from_white_alpha(0x33));
    p.circle_stroke(c, 32.0, Stroke::new(1.0_f32, Color32::from_white_alpha(0x66)));
    text(p, c, Align2::CENTER_CENTER, "♫", 30.0, Color32::WHITE, false);
    text(p, Pos2::new(rect.left() + 34.0, rect.top() + 120.0), Align2::LEFT_TOP, "Museek", 34.0, Color32::WHITE, true);
    paragraph(ui, Pos2::new(rect.left() + 34.0, rect.top() + 166.0), "Your music, floating above everything.", 14.0, Color32::from_white_alpha(0xE0), 210.0);
    let mut y = rect.top() + 224.0;
    for line in ["Spotify and Apple Music", "Lyrics, chat and voice commands", "Eight looks, fully customizable", "Light on your PC — built in Rust"] {
        text(p, Pos2::new(rect.left() + 34.0, y), Align2::LEFT_TOP, "✓", 13.0, Color32::WHITE, true);
        let h = paragraph(ui, Pos2::new(rect.left() + 54.0, y), line, 12.5, Color32::from_white_alpha(0xE6), 190.0);
        y += h + 12.0;
    }
    text(p, Pos2::new(rect.left() + 34.0, rect.bottom() - 46.0), Align2::LEFT_TOP, &format!("v{}", updater::current_version()), 10.5, Color32::from_white_alpha(0xAA), false);
    text(p, Pos2::new(rect.left() + 34.0, rect.bottom() - 30.0), Align2::LEFT_TOP, "Not affiliated with Spotify or Apple.", 10.5, Color32::from_white_alpha(0xAA), false);
}

fn input(ui: &mut Ui, rect: Rect, value: &mut String, hint: &str, password: bool) {
    ui.painter().rect_filled(rect, Rounding::same(11.0), Color32::from_white_alpha(0x14));
    let mut edit = TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY).margin(Vec2::new(12.0, 9.0)).frame(false).text_color(Color32::WHITE);
    if password {
        edit = edit.password(true);
    }
    ui.put(rect, edit);
    ui.painter().rect_stroke(rect, Rounding::same(11.0), Stroke::new(1.0_f32, Color32::from_white_alpha(0x33)));
}

impl MuseekApp {
    pub fn show_welcome(&mut self, ctx: &Context, s: &mut Settings, snap: &Snap) {
        let Some(mut w) = self.welcome.take() else { return };
        let mut close = false;
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let mut vb = egui::ViewportBuilder::default().with_title("Museek — Welcome").with_inner_size([840.0, 540.0]).with_resizable(false);
        if let Some(m) = monitor {
            vb = vb.with_position([(m.x - 840.0) / 2.0, (m.y - 540.0) / 2.0]);
        }

        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("museek-welcome"), vb, |ctx, _class| {
            egui::CentralPanel::default().frame(egui::Frame::none().fill(INK)).show(ctx, |ui| {
                let full = ui.max_rect();
                brand(ui, Rect::from_min_size(full.min, Vec2::new(280.0, full.height())));
                let area = Rect::from_min_max(Pos2::new(full.left() + 320.0, full.top() + 34.0), Pos2::new(full.right() - 40.0, full.bottom() - 30.0));
                if w.first_run {
                    self.welcome_first_run(ui, ctx, s, snap, &mut w, area, &mut close);
                } else {
                    self.welcome_returning(ui, ctx, s, snap, &mut w, area, &mut close);
                }
                self.native_overlay(ui, s, &mut w, full);
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
        });

        if close {
            if w.first_run {
                if s.music_source.is_empty() {
                    s.music_source = if s.spotify_client_id.trim().is_empty() { "windows".into() } else { "spotify".into() };
                }
                s.welcome_done = true;
                s.last_seen_version = crate::updater::current_version().to_string();
            }
            if s.music_source == "local" {
                self.tab = Tab::Player;
            }
            self.commit(s);
            self.send(Cmd::SourceChanged);
            self.client_id_input = s.spotify_client_id.clone();
        } else {
            self.welcome = Some(w);
        }
    }

    /// "How should Spotify play?" — official player / other device / (when built in) the unofficial native player.
    fn engine_picker(&mut self, ui: &mut Ui, s: &mut Settings, w: &mut Welcome, x: f32, y: f32, width: f32) {
        text(ui.painter(), Pos2::new(x, y), Align2::LEFT_TOP, "How should Spotify play?", 12.0, DIM, false);
        let mut items: Vec<(&str, &str)> = vec![("web", "Official player"), ("remote", "Other device")];
        if crate::native::AVAILABLE {
            items.push(("native", "Native (unofficial)"));
        }
        let n = items.len() as f32;
        let gap = 8.0;
        let bw = (width - gap * (n - 1.0)) / n;
        let current = s.spotify_engine_kind();
        for (i, (key, label)) in items.iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(x + i as f32 * (bw + gap), y + 20.0), Vec2::new(bw, 30.0));
            if button(ui, r, label, current == *key, &format!("engine{i}")) {
                if *key == "native" && !s.native_consent {
                    w.native_confirm = true;
                } else {
                    s.spotify_engine = key.to_string();
                    s.spotify_in_app = *key != "remote";
                }
            }
        }
    }

    /// The warning you must accept before the unofficial native player can be turned on.
    fn native_overlay(&mut self, ui: &mut Ui, s: &mut Settings, w: &mut Welcome, full: Rect) {
        if !w.native_confirm {
            return;
        }
        ui.interact(full, ui.id().with("native-block"), Sense::click()); // nothing underneath reacts
        ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(0xDD));
        let card = Rect::from_center_size(full.center(), Vec2::new(560.0, 330.0));
        {
            let p = ui.painter();
            p.rect_filled(card, Rounding::same(16.0), Color32::from_rgb(0x14, 0x1B, 0x2E));
            p.rect_stroke(card, Rounding::same(16.0), Stroke::new(1.0_f32, Color32::from_rgb(0xFB, 0xBF, 0x24)));
            text(p, Pos2::new(card.left() + 24.0, card.top() + 22.0), Align2::LEFT_TOP, "Native player — please read", 20.0, Color32::WHITE, true);
        }
        let _ = paragraph(ui, Pos2::new(card.left() + 24.0, card.top() + 62.0), crate::native::WARNING, 12.5, Color32::from_gray(0xCB), card.width() - 48.0);
        if button(ui, Rect::from_min_size(Pos2::new(card.left() + 24.0, card.bottom() - 58.0), Vec2::new(210.0, 38.0)), "I understand — enable it", true, "native-ok") {
            s.native_consent = true;
            s.spotify_engine = "native".into();
            s.spotify_in_app = true;
            s.music_source = "spotify".into();
            w.native_confirm = false;
        }
        if button(ui, Rect::from_min_size(Pos2::new(card.right() - 144.0, card.bottom() - 58.0), Vec2::new(120.0, 38.0)), "Cancel", false, "native-no") {
            w.native_confirm = false;
        }
    }

    fn sign_in_block(&mut self, ui: &mut Ui, s: &mut Settings, snap: &Snap, w: &mut Welcome, x: f32, y: f32, width: f32) -> f32 {
        let mut y = y;
        text(ui.painter(), Pos2::new(x, y), Align2::LEFT_TOP, "Spotify Client ID", 12.0, DIM, false);
        y += 20.0;
        input(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(width, 36.0)), &mut w.client_id, "Paste your Client ID", false);
        y += 46.0;
        let h = paragraph(ui, Pos2::new(x, y), "Create a free app at developer.spotify.com/dashboard, add the redirect URI http://127.0.0.1:8888/callback and copy its Client ID here. (Spotify requires Premium for the app owner.)", 11.5, DIM, width);
        y += h + 12.0;
        if snap.user_name.is_some() {
            text(ui.painter(), Pos2::new(x, y), Align2::LEFT_TOP, &format!("✓ Signed in as {}", snap.user_name.clone().unwrap_or_default()), 13.5, Color32::from_rgb(0x34, 0xD3, 0x99), true);
        } else {
            let label = if snap.signin_busy { "Cancel" } else { "Sign in with Spotify" };
            if button(ui, Rect::from_min_size(Pos2::new(x, y), Vec2::new(190.0, 38.0)), label, !snap.signin_busy, "signin") {
                if snap.signin_busy {
                    self.send(Cmd::CancelSignIn);
                } else {
                    s.spotify_client_id = w.client_id.trim().to_string();
                    s.music_source = "spotify".into();
                    self.commit(s);
                    self.send(Cmd::SignIn);
                }
            }
            if !snap.signin_msg.is_empty() {
                paragraph(ui, Pos2::new(x + 204.0, y + 4.0), &snap.signin_msg, 11.5, DIM, width - 204.0);
            }
        }
        y + 38.0
    }

    #[allow(clippy::too_many_arguments)]
    fn welcome_first_run(&mut self, ui: &mut Ui, ctx: &Context, s: &mut Settings, snap: &Snap, w: &mut Welcome, area: Rect, close: &mut bool) {
        let x = area.left();
        let width = area.width();
        // step dots
        for i in 0..3 {
            let (wd, c) = if i == w.page { (22.0, PURPLE) } else { (8.0, Color32::from_white_alpha(0x44)) };
            let xs: f32 = (0..i).map(|j| if j == w.page { 28.0 } else { 14.0 }).sum();
            ui.painter().rect_filled(Rect::from_min_size(Pos2::new(area.right() - 60.0 + xs, area.top() - 18.0), Vec2::new(wd, 8.0)), Rounding::same(4.0), c);
        }
        let nav_y = area.bottom() - 40.0;
        match w.page {
            0 => {
                text(ui.painter(), Pos2::new(x, area.top() + 10.0), Align2::LEFT_TOP, "Connect your music", 26.0, Color32::WHITE, true);
                text(ui.painter(), Pos2::new(x, area.top() + 48.0), Align2::LEFT_TOP, "Pick where you listen. You can switch any time in Customize.", 13.0, DIM, false);
                let cw = (width - 24.0) / 3.0;
                for (i, (key, title, sub)) in [("spotify", "Spotify", "Queue, likes, volume"), ("windows", "Apple Music", "Follows Windows media"), ("local", "Built-in player", "Your files + free music")].iter().enumerate() {
                    let r = Rect::from_min_size(Pos2::new(x + i as f32 * (cw + 12.0), area.top() + 84.0), Vec2::new(cw, 92.0));
                    let resp = ui.interact(r, ui.id().with(("source", i)), Sense::click());
                    let sel = w.source == *key;
                    let p = ui.painter();
                    p.rect_filled(r, Rounding::same(14.0), if sel { with_alpha(PURPLE, 0x26) } else { Color32::from_white_alpha(0x0D) });
                    p.rect_stroke(r, Rounding::same(14.0), Stroke::new(if sel { 2.0_f32 } else { 1.0 }, if sel { PURPLE } else { Color32::from_white_alpha(0x33) }));
                    gradient_circle(p, Pos2::new(r.left() + 32.0, r.top() + 28.0), 15.0, PURPLE, PINK);
                    text(p, Pos2::new(r.left() + 32.0, r.top() + 28.0), Align2::CENTER_CENTER, if i == 0 { "S" } else { "♪" }, 15.0, Color32::WHITE, true);
                    text(p, Pos2::new(r.left() + 16.0, r.top() + 52.0), Align2::LEFT_TOP, title, 14.5, Color32::WHITE, true);
                    text_fit(p, Pos2::new(r.left() + 16.0, r.top() + 71.0), sub, 11.0, DIM, false, cw - 24.0);
                    if resp.clicked() {
                        w.source = key.to_string();
                        s.music_source = w.source.clone();
                    }
                }
                let dy = area.top() + 196.0;
                if w.source == "spotify" {
                    let after = self.sign_in_block(ui, s, snap, w, x, dy, width);
                    self.engine_picker(ui, s, w, x, after + 16.0, width);
                } else if w.source == "local" {
                    paragraph(ui, Pos2::new(x, dy), "Museek plays music itself — no Spotify or Apple needed. Add a folder of your own songs (mp3, flac, wav, ogg, m4a, aac), or search the free Audius catalog of independent artists. Queue, shuffle, repeat, favourites, lyrics and hotkeys all work.", 12.5, DIM, width);
                } else {
                    paragraph(ui, Pos2::new(x, dy), "No sign-in needed. Open the Apple Music app (or music.apple.com in your browser), play a song and Museek picks it up. Windows doesn't share the queue, search or likes, so those stay hidden.", 12.5, DIM, width);
                }
                let can_continue = w.source != "spotify" || snap.user_name.is_some();
                if w.source == "spotify" && !can_continue && link(ui, Pos2::new(x, nav_y + 10.0), "Skip sign-in for now", DIM, "skip") {
                    w.page = 1;
                }
                if button(ui, Rect::from_min_size(Pos2::new(area.right() - 120.0, nav_y), Vec2::new(120.0, 38.0)), "Next", true, "next0") && (can_continue || w.source == "spotify") {
                    s.music_source = w.source.clone();
                    if !w.client_id.trim().is_empty() {
                        s.spotify_client_id = w.client_id.trim().to_string();
                    }
                    w.page = 1;
                }
            }
            1 => {
                text(ui.painter(), Pos2::new(x, area.top() + 10.0), Align2::LEFT_TOP, "Choose your look", 26.0, Color32::WHITE, true);
                text(ui.painter(), Pos2::new(x, area.top() + 48.0), Align2::LEFT_TOP, "Tap one to apply it. Every detail stays adjustable later.", 13.0, DIM, false);
                let cols = 4;
                let cw = (width - 8.0 * (cols as f32 - 1.0)) / cols as f32;
                for (i, look) in looks::ALL.iter().enumerate() {
                    let (cx, cy) = ((i % cols) as f32, (i / cols) as f32);
                    let r = Rect::from_min_size(Pos2::new(x + cx * (cw + 8.0), area.top() + 90.0 + cy * (cw * 0.72 + 36.0)), Vec2::new(cw, cw * 0.72));
                    let resp = ui.interact(r, ui.id().with(("look", i)), Sense::click());
                    look_preview(ui.painter(), r, look);
                    let selected = s.look == look.key;
                    if selected || resp.hovered() {
                        ui.painter().rect_stroke(r.expand(2.0), Rounding::same(10.0), Stroke::new(2.0_f32, if selected { PURPLE } else { Color32::from_white_alpha(0x60) }));
                    }
                    text(ui.painter(), Pos2::new(r.left() + 2.0, r.bottom() + 6.0), Align2::LEFT_TOP, look.name, 11.5, Color32::WHITE, true);
                    if resp.clicked() {
                        looks::apply(s, look);
                    }
                }
                if link(ui, Pos2::new(x, nav_y + 10.0), "‹ Back", DIM, "back1") {
                    w.page = 0;
                }
                if button(ui, Rect::from_min_size(Pos2::new(area.right() - 120.0, nav_y), Vec2::new(120.0, 38.0)), "Next", true, "next1") {
                    w.page = 2;
                }
            }
            _ => {
                text(ui.painter(), Pos2::new(x, area.top() + 10.0), Align2::LEFT_TOP, "Almost there", 26.0, Color32::WHITE, true);
                text(ui.painter(), Pos2::new(x, area.top() + 48.0), Align2::LEFT_TOP, "Two optional extras, then you're in.", 13.0, DIM, false);
                text(ui.painter(), Pos2::new(x, area.top() + 96.0), Align2::LEFT_TOP, "Gemini API key — turns on the chatbot and mood requests", 12.0, DIM, false);
                input(ui, Rect::from_min_size(Pos2::new(x, area.top() + 118.0), Vec2::new(width, 36.0)), &mut w.gemini, "Optional — aistudio.google.com/apikey", true);
                let mut auto = sys::autostart_enabled();
                let r1 = Rect::from_min_size(Pos2::new(x, area.top() + 176.0), Vec2::new(width, 30.0));
                text(ui.painter(), r1.left_center(), Align2::LEFT_CENTER, "Start Museek with Windows", 13.0, Color32::WHITE, false);
                if switch_at(ui, &super::theme::Theme::from(s), Rect::from_center_size(Pos2::new(r1.right() - 19.0, r1.center().y), Vec2::new(38.0, 20.0)), &mut auto) {
                    sys::set_autostart(auto);
                }
                let r2 = Rect::from_min_size(Pos2::new(x, area.top() + 214.0), Vec2::new(width, 40.0));
                text(ui.painter(), r2.left_top() + Vec2::new(0.0, 4.0), Align2::LEFT_TOP, "Show this screen when Museek starts", 13.0, Color32::WHITE, false);
                text(ui.painter(), r2.left_top() + Vec2::new(0.0, 22.0), Align2::LEFT_TOP, "It continues automatically after 3 seconds", 11.0, DIM, false);
                switch_at(ui, &super::theme::Theme::from(s), Rect::from_center_size(Pos2::new(r2.right() - 19.0, r2.center().y), Vec2::new(38.0, 20.0)), &mut s.show_sign_in_on_start);
                if link(ui, Pos2::new(x, nav_y + 10.0), "‹ Back", DIM, "back2") {
                    w.page = 1;
                }
                if button(ui, Rect::from_min_size(Pos2::new(area.right() - 160.0, nav_y), Vec2::new(160.0, 38.0)), "Start Museek", true, "finish") {
                    if !w.gemini.trim().is_empty() {
                        s.set_gemini_key(&w.gemini);
                    }
                    s.music_source = w.source.clone();
                    if !w.client_id.trim().is_empty() {
                        s.spotify_client_id = w.client_id.trim().to_string();
                    }
                    *close = true;
                }
            }
        }
        let _ = ctx;
    }

    #[allow(clippy::too_many_arguments)]
    fn welcome_returning(&mut self, ui: &mut Ui, ctx: &Context, s: &mut Settings, snap: &Snap, w: &mut Welcome, area: Rect, close: &mut bool) {
        let x = area.left();
        let width = area.width();
        let no_login = s.music_source == "windows" || s.music_source == "local";
        let ready = no_login || snap.connected;
        let name = if no_login { Some(if s.music_source == "local" { "Built-in player".to_string() } else { "Apple Music & others".to_string() }) } else { snap.user_name.clone() };

        let c = Pos2::new(x + 32.0, area.top() + 60.0);
        gradient_circle(ui.painter(), c, 32.0, PURPLE, PINK);
        let initial = name.as_deref().and_then(|n| n.chars().next()).map(|ch| ch.to_uppercase().to_string()).unwrap_or_else(|| "♫".into());
        text(ui.painter(), c, Align2::CENTER_CENTER, &initial, 28.0, Color32::WHITE, true);

        if ready {
            let title = if no_login { "Welcome back".to_string() } else { format!("Welcome back, {}", name.unwrap_or_else(|| "friend".into())) };
            text(ui.painter(), Pos2::new(x, area.top() + 112.0), Align2::LEFT_TOP, &title, 28.0, Color32::WHITE, true);
            text(ui.painter(), Pos2::new(x, area.top() + 152.0), Align2::LEFT_TOP, if no_login { if s.music_source == "local" { "Your own music, built in." } else { "Following whatever Windows is playing." } } else { "Signed in to Spotify." }, 13.5, DIM, false);
            if button(ui, Rect::from_min_size(Pos2::new(x, area.top() + 192.0), Vec2::new(150.0, 40.0)), "Continue", true, "continue") {
                *close = true;
            }
            if s.show_sign_in_on_start && !w.auto_stopped {
                let since = *w.ready_since.get_or_insert_with(Instant::now);
                let left = 3u64.saturating_sub(since.elapsed().as_secs());
                text(ui.painter(), Pos2::new(x, area.top() + 244.0), Align2::LEFT_TOP, &format!("Continuing in {left}… (click anywhere to stay on this screen)"), 11.5, DIM, false);
                if since.elapsed() >= Duration::from_secs(3) {
                    *close = true;
                }
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        } else {
            text(ui.painter(), Pos2::new(x, area.top() + 112.0), Align2::LEFT_TOP, "Sign in to continue", 28.0, Color32::WHITE, true);
            text(ui.painter(), Pos2::new(x, area.top() + 152.0), Align2::LEFT_TOP, "Museek needs you to sign in to Spotify.", 13.5, DIM, false);
            self.sign_in_block(ui, s, snap, w, x, area.top() + 188.0, width);
        }

        let ly = area.top() + 330.0;
        if no_login {
            if link(ui, Pos2::new(x, ly), "Use Spotify instead", CYAN, "to-spotify") {
                s.music_source = "spotify".into();
                self.commit(s);
                self.send(Cmd::SourceChanged);
            }
        } else {
            if link(ui, Pos2::new(x, ly), "Use Apple Music / Windows media instead", CYAN, "to-windows") {
                s.music_source = "windows".into();
                self.commit(s);
                self.send(Cmd::SourceChanged);
                *close = true;
            }
            if snap.user_name.is_some() && link(ui, Pos2::new(x + 280.0, ly), "Sign out", DIM, "signout") {
                self.send(Cmd::SignOut);
            }
        }
        let tr = Rect::from_min_size(Pos2::new(x, area.bottom() - 32.0), Vec2::new(width, 26.0));
        text(ui.painter(), tr.left_center(), Align2::LEFT_CENTER, "Show this screen when Museek starts", 12.5, Color32::WHITE, false);
        switch_at(ui, &super::theme::Theme::from(s), Rect::from_center_size(Pos2::new(tr.right() - 19.0, tr.center().y), Vec2::new(38.0, 20.0)), &mut s.show_sign_in_on_start);

        if ctx.input(|i| i.pointer.any_pressed()) {
            w.auto_stopped = true;
        }
    }
}
