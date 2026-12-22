//! The Customize tab: look gallery with live previews, account & sign-in, layout, colours, accessibility, hotkeys, updates.
use super::draw::*;
use super::main_view::pretty_key;
use super::theme::Theme;
use super::welcome::Welcome;
use super::{MuseekApp, Snap};
use crate::hub::Cmd;
use crate::settings::{default_hotkeys, Settings};
use crate::{eq, looks, sys, updater, util};
use eframe::egui::{self, Align2, Color32, Context, Painter, Pos2, Rect, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2, ViewportCommand};

const ACCENTS: [&str; 8] = ["#8B5CF6", "#06B6D4", "#EC4899", "#1DB954", "#F97316", "#3B82F6", "#EF4444", "#EAB308"];
const BACKGROUNDS: [&str; 7] = ["#0F172A", "#000000", "#1E1B4B", "#4C0519", "#022C22", "#2E1065", "#1C1917"];

// ------------------------------------------------------------------------------- helpers ----
fn card(ui: &mut Ui, t: &Theme, title: &str, open: &mut bool, body: impl FnOnce(&mut Ui)) {
    egui::Frame::none()
        .fill(t.card)
        .stroke(Stroke::new(1.0_f32, t.card_border))
        .rounding(t.card_radius)
        .inner_margin(egui::Margin::symmetric(14.0, 11.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::click());
            text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, title, 12.5, t.fg, true);
            text(ui.painter(), rect.right_center(), Align2::RIGHT_CENTER, if *open { "▾" } else { "▸" }, 12.0, t.fg_faint, false);
            if resp.clicked() {
                *open = !*open;
            }
            if *open {
                ui.add_space(8.0);
                body(ui);
            }
        });
    ui.add_space(8.0);
}

fn hint(ui: &mut Ui, t: &Theme, msg: &str) {
    ui.label(egui::RichText::new(msg).size(10.5).color(t.fg_faint));
}

fn toggle_row(ui: &mut Ui, t: &Theme, label: &str, hint: Option<&str>, value: &mut bool) -> bool {
    let h = if hint.is_some() { 38.0 } else { 30.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    {
        let p = ui.painter();
        let ty = if hint.is_some() { rect.top() + 4.0 } else { rect.center().y - 7.0 };
        text_fit(p, Pos2::new(rect.left(), ty), label, 12.0, t.fg_dim, false, rect.width() - 56.0);
        if let Some(hn) = hint {
            text_fit(p, Pos2::new(rect.left(), ty + 15.0), hn, 10.0, t.fg_faint, false, rect.width() - 56.0);
        }
    }
    let sw = Rect::from_center_size(Pos2::new(rect.right() - 19.0, rect.center().y), Vec2::new(38.0, 20.0));
    switch_at(ui, t, sw, value)
}

fn slider_row(ui: &mut Ui, t: &Theme, label: &str, value: &mut f32, min: f32, max: f32, fmt: &dyn Fn(f32) -> String) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 18.0), Sense::hover());
    text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, label, 12.0, t.fg_dim, false);
    text(ui.painter(), rect.right_center(), Align2::RIGHT_CENTER, &fmt(*value), 12.0, t.accent, true);
    let w = ui.available_width();
    let r = slider(ui, t, value, min, max, w);
    ui.add_space(4.0);
    r
}

fn chips_row(ui: &mut Ui, t: &Theme, items: &[(&str, &str)], current: &str) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for (key, label) in items {
            if chip(ui, t, label, current == *key).clicked() {
                picked = Some(key.to_string());
            }
        }
    });
    picked
}

fn swatch_row(ui: &mut Ui, colors: &[&str], current: &str) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
        for hex in colors {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
            let c = util::parse_hex(hex).map(|c| Color32::from_rgb(c[0], c[1], c[2])).unwrap_or(Color32::GRAY);
            ui.painter().circle_filled(r.center(), 11.0, c);
            let selected = current.eq_ignore_ascii_case(hex);
            ui.painter().circle_stroke(r.center(), 11.5, Stroke::new(if selected { 2.0_f32 } else { 1.0 }, if selected { Color32::WHITE } else { Color32::from_white_alpha(0x50) }));
            if resp.clicked() {
                picked = Some(hex.to_string());
            }
        }
    });
    picked
}

// -------------------------------------------------------------------------- look previews ----
fn hexc(h: &str) -> [u8; 3] {
    util::parse_hex(h).unwrap_or([128, 128, 128])
}

/// A small live mock-up of a look: panel, cover, text, progress bar and the real play-button shape.
pub fn look_preview(p: &Painter, rect: Rect, l: &looks::Look) {
    let dark = l.theme != "light";
    let bg = hexc(l.bg);
    let acc = hexc(l.accent);
    let accent = Color32::from_rgb(acc[0], acc[1], acc[2]);
    let fg = if dark { Color32::from_rgb(0xF8, 0xFA, 0xFC) } else { Color32::from_rgb(0x0F, 0x17, 0x2A) };
    let k = rect.width() / 420.0;

    // "wallpaper" behind the glass, so see-through looks read as glass
    p.rect_filled(rect, Rounding::same(8.0), Color32::from_rgb(0x4C, 0x1D, 0x95));
    gradient_rect_h(p, rect.shrink(1.5), Color32::from_rgb(0x4C, 0x1D, 0x95), Color32::from_rgb(0x0E, 0x74, 0x90));

    let panel = rect.shrink(6.0);
    let rad = Rounding::same((l.radius as f32 * k * 1.4).max(3.0));
    p.rect_filled(panel, rad, Color32::from_rgba_unmultiplied(bg[0], bg[1], bg[2], (l.opacity.clamp(0.2, 1.0) * 255.0) as u8));
    p.rect_stroke(
        panel,
        rad,
        Stroke::new((l.border.min(2)) as f32, if l.border_accent { with_alpha(accent, 0xCC) } else if dark { Color32::from_white_alpha(0x40) } else { Color32::from_black_alpha(0x30) }),
    );
    if l.glow {
        radial_glow(p, Pos2::new(panel.left() + panel.width() * 0.3, panel.top() + panel.height() * 0.2), panel.width() * 0.4, with_alpha(accent, 0x55));
    }

    // title-bar dots + brand line
    for i in 0..3 {
        let col = if l.dots == "mono" {
            with_alpha(fg, 0x66)
        } else {
            [Color32::from_rgb(0xEF, 0x44, 0x44), Color32::from_rgb(0xEA, 0xB3, 0x08), Color32::from_rgb(0x22, 0xC5, 0x5E)][i]
        };
        p.circle_filled(Pos2::new(panel.left() + 11.0 + i as f32 * 8.0, panel.top() + 9.0), 2.5, col);
    }
    p.rect_filled(Rect::from_min_size(Pos2::new(panel.left() + 38.0, panel.top() + 7.5), Vec2::new(panel.width() * 0.16, 3.0)), Rounding::same(1.5), with_alpha(fg, 0x66));

    // cover + text lines
    let art = (panel.height() * 0.30).round();
    let art_rect = Rect::from_min_size(Pos2::new(panel.left() + 10.0, panel.top() + 20.0), Vec2::splat(art));
    p.rect_filled(art_rect, Rounding::same((l.card_radius as f32 * k * 1.4).max(2.0)), accent);
    gradient_rect_h(p, art_rect.shrink(1.0), accent, Color32::from_rgb(0xEC, 0x48, 0x99));
    let tx = art_rect.right() + 8.0;
    let bar = |x: f32, y: f32, w: f32, h: f32, c: Color32| p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)), Rounding::same(1.5), c);
    bar(tx, panel.top() + 24.0, panel.width() * 0.36, 4.0, fg);
    bar(tx, panel.top() + 33.0, panel.width() * 0.24, 3.0, with_alpha(fg, 0x8C));
    bar(tx, panel.top() + 40.0, panel.width() * 0.15, 3.0, with_alpha(fg, 0x55));

    // progress bar
    let bh = (l.progress as f32 * k * 1.6).max(2.0);
    let by = art_rect.bottom() + 9.0;
    let rr = if l.progress_round { bh / 2.0 } else { 1.0 };
    let track = Rect::from_min_size(Pos2::new(panel.left() + 10.0, by), Vec2::new(panel.width() - 20.0, bh));
    p.rect_filled(track, Rounding::same(rr), with_alpha(fg, 0x33));
    let fill = Rect::from_min_size(track.min, Vec2::new(track.width() * 0.42, bh));
    p.rect_filled(fill, Rounding::same(rr), accent);

    // controls
    let cy = panel.bottom() - 13.0;
    let cx = panel.center().x;
    p.circle_filled(Pos2::new(cx - 30.0, cy), 3.0, with_alpha(fg, 0x88));
    p.circle_filled(Pos2::new(cx + 30.0, cy), 3.0, with_alpha(fg, 0x88));
    let c = Pos2::new(cx, cy);
    let mut glyph = Color32::WHITE;
    match l.play_style {
        "solid" => {
            p.circle_filled(c, 8.5, accent);
        }
        "square" => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(17.0)), Rounding::same(5.0), accent);
        }
        "outline" => {
            p.circle_stroke(c, 8.0, Stroke::new(1.6_f32, accent));
            glyph = accent;
        }
        "ghost" => glyph = fg,
        _ => gradient_circle(p, c, 8.5, accent, Color32::from_rgb(0xEC, 0x48, 0x99)),
    }

    icon(p, Icon::Play, c, 9.0, glyph);
}

fn look_gallery(ui: &mut Ui, t: &Theme, current: &str) -> Option<&'static looks::Look> {
    let mut picked = None;
    let cw = ((ui.available_width() - 8.0) / 2.0).floor().max(120.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        for look in looks::ALL.iter() {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(cw, cw * 0.66 + 24.0), Sense::click());
            let preview = Rect::from_min_size(rect.min, Vec2::new(cw, cw * 0.66));
            look_preview(ui.painter(), preview, look);
            let selected = look.key == current;
            if selected || resp.hovered() {
                ui.painter().rect_stroke(preview.expand(2.0), Rounding::same(10.0), Stroke::new(2.0_f32, if selected { t.accent } else { Color32::from_white_alpha(0x60) }));
            }
            text(ui.painter(), Pos2::new(rect.left() + 2.0, preview.bottom() + 6.0), Align2::LEFT_TOP, look.name, 11.5, t.fg, true);
            if resp.clicked() {
                picked = Some(look);
            }
        }
    });
    picked
}

// ------------------------------------------------------------------------------- the tab ----
impl MuseekApp {
    fn is_open(&self, key: &str) -> bool {
        *self.open.get(key).unwrap_or(&false)
    }

    pub fn tab_customize(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(rect.width() - 10.0);
                self.cz_look(ui, s, t);
                self.cz_account(ui, s, t, snap);
                self.cz_card(ui, s, t, snap);
                self.cz_panels(ui, s, t);
                self.cz_appearance(ui, s, t);
                self.cz_sound(ui, s, t, snap);
                self.cz_voice(ctx, ui, s, t);
                self.cz_discord(ui, s, t);
                self.cz_access(ctx, ui, s, t);
                self.cz_behaviour(ui, s, t);
                self.cz_hotkeys(ui, s, t);
                self.cz_updates(ctx, ui, s, t, snap);
                self.cz_reset(ui, s, t);
            });
        });
    }

    fn cz_look(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("look");
        card(ui, t, "Look", &mut open, |ui| {
            hint(ui, t, "Pick a style — each one sets colours, shapes and spacing. Tweak anything below afterwards.");
            ui.add_space(6.0);
            if let Some(l) = look_gallery(ui, t, &s.look) {
                self.look_undo = Some(looks::Snapshot::capture(s));
                looks::apply(s, l);
                self.toast(format!("Look: {}", l.name));
            }
            ui.add_space(4.0);
            if let Some(k) = chips_row(ui, t, &[("comfortable", "Comfortable"), ("compact", "Compact")], &s.density) {
                s.density = k;
            }
            if self.look_undo.is_some() {
                ui.add_space(4.0);
                if pill_button(ui, t, "Undo last look change", false).clicked() {
                    if let Some(snap) = self.look_undo.take() {
                        snap.restore(s);
                    }
                }
            }
        });
        self.open.insert("look", open);
    }

    fn cz_account(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap) {
        let mut open = self.is_open("account");
        card(ui, t, "Account & sign-in", &mut open, |ui| {
            let current = match s.music_source.as_str() {
                "windows" => "windows",
                "local" => "local",
                _ => "spotify",
            };
            if let Some(k) = chips_row(ui, t, &[("spotify", "Spotify"), ("windows", "Apple Music / Windows media"), ("local", "Built-in player")], current) {
                if k == "local" {
                    self.tab = super::Tab::Player;
                }
                s.music_source = k;
                self.commit(s);
                self.send(Cmd::SourceChanged);
            }
            ui.add_space(6.0);

            if s.music_source == "local" {
                hint(ui, t, "Plays your own music files (mp3, flac, wav, ogg, m4a, aac) and free music from the Audius catalog. No account needed. Open the Player tab to add a folder or search.");
            } else if s.music_source == "windows" {
                hint(ui, t, "Follows the Apple Music app for Windows (or its website in Edge/Chrome), YouTube Music, iTunes, VLC… No queue, search or likes.");
                ui.add_space(4.0);
                hint(ui, t, "Only follow this app (optional)");
                let r = ui.add(TextEdit::singleline(&mut self.filter_input).hint_text("e.g. apple, chrome, vlc").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                self.focus_guard(&r, false);
                if enter || pill_button(ui, t, "Set", false).clicked() {
                    let f = self.filter_input.trim();
                    s.media_app_filter = if f.is_empty() { "auto".into() } else { f.to_string() };
                    self.commit(s);
                    self.send(Cmd::Refresh);
                }
            } else {
                if let Some(name) = &snap.user_name {
                    ui.label(egui::RichText::new(format!("✓ Signed in as {name}")).size(12.5).color(Color32::from_rgb(0x34, 0xD3, 0x99)));
                    if pill_button(ui, t, "Sign out of Spotify", false).clicked() {
                        self.send(Cmd::SignOut);
                    }
                } else {
                    hint(ui, t, "Spotify Client ID (from developer.spotify.com/dashboard; redirect URI http://127.0.0.1:8888/callback)");
                    let r = ui.add(TextEdit::singleline(&mut self.client_id_input).hint_text("Paste your Client ID").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
                    self.focus_guard(&r, false);
                    ui.add_space(4.0);
                    if snap.signin_busy {
                        if pill_button(ui, t, "Cancel sign-in", false).clicked() {
                            self.send(Cmd::CancelSignIn);
                        }
                    } else if pill_button(ui, t, "Sign in with Spotify", true).clicked() {
                        s.spotify_client_id = self.client_id_input.trim().to_string();
                        s.music_source = "spotify".into();
                        self.commit(s);
                        self.send(Cmd::SignIn);
                    }
                    if !snap.signin_msg.is_empty() {
                        hint(ui, t, &snap.signin_msg);
                    }
                }
            }

            if s.music_source == "spotify" {
                ui.add_space(6.0);
                hint(ui, t, "How should Spotify play?");
                let kind = s.spotify_engine_kind();
                let mut items: Vec<(&str, &str)> = vec![("web", "Official player"), ("remote", "Other device")];
                if crate::native::AVAILABLE {
                    items.push(("native", "Native (unofficial)"));
                }
                if let Some(k) = chips_row(ui, t, &items, kind) {
                    if k == "native" && !s.native_consent {
                        self.native_confirm = true;
                    } else {
                        s.spotify_engine = k.clone();
                        s.spotify_in_app = k != "remote";
                        self.commit(s);
                        self.send(Cmd::SourceChanged);
                    }
                }
                if !crate::native::AVAILABLE {
                    hint(ui, t, "The native player isn't part of this build (build with --features native-spotify).");
                }
                if self.native_confirm {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(crate::native::WARNING).size(11.0).color(egui::Color32::from_rgb(0xFB, 0xBF, 0x24)));
                    ui.horizontal(|ui| {
                        if pill_button(ui, t, "I understand — enable it", true).clicked() {
                            s.native_consent = true;
                            s.spotify_engine = "native".into();
                            s.spotify_in_app = true;
                            self.native_confirm = false;
                            self.commit(s);
                            self.send(Cmd::SourceChanged);
                        }
                        if pill_button(ui, t, "Cancel", false).clicked() {
                            self.native_confirm = false;
                        }
                    });
                }
                if kind == "web" {
                    toggle_row(ui, t, "Use Museek's hidden engine (no browser)", Some("Off = a browser tab plays the audio"), &mut s.spotify_embedded);
                }
            }
            ui.add_space(8.0);
            hint(ui, t, if s.gemini_api_key_protected.is_empty() { "Gemini API key (optional — chatbot and mood requests)" } else { "Gemini key saved. Paste a new one to replace it." });
            let r = ui.add(TextEdit::singleline(&mut self.gemini_input).password(true).hint_text("aistudio.google.com/apikey").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
            self.focus_guard(&r, false);
            if !self.gemini_input.is_empty() && pill_button(ui, t, "Save key", false).clicked() {
                s.set_gemini_key(&self.gemini_input);
                self.gemini_input.clear();
                self.toast("Gemini key saved");
            }
            ui.add_space(6.0);
            toggle_row(ui, t, "Show the welcome screen when Museek starts", Some("Continues by itself after 3 seconds"), &mut s.show_sign_in_on_start);
            if pill_button(ui, t, "Open the welcome screen", false).clicked() {
                self.welcome = Some(Welcome::new(false, s));
            }
        });
        self.open.insert("account", open);
    }

    fn cz_card(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap) {
        let mut open = self.is_open("card");
        card(ui, t, "Now playing card", &mut open, |ui| {
            toggle_row(ui, t, "Album art", None, &mut s.show_art);
            toggle_row(ui, t, "Artist name", None, &mut s.show_artist_name);
            toggle_row(ui, t, "Album name", None, &mut s.show_album);
            toggle_row(ui, t, "Progress bar", Some("Click it to seek"), &mut s.show_progress);
            toggle_row(ui, t, "Time labels", None, &mut s.show_time_text);
            toggle_row(ui, t, "Playback controls", None, &mut s.show_controls);
            let mut both = s.show_shuffle_button || s.show_repeat_button;
            if toggle_row(ui, t, "Shuffle & repeat buttons", None, &mut both) {
                s.show_shuffle_button = both;
                s.show_repeat_button = both;
            }
            toggle_row(ui, t, "Like button", if snap.caps.like { None } else { Some("Spotify only") }, &mut s.show_like_button);
            toggle_row(ui, t, "Status bar at the bottom", None, &mut s.show_footer);
        });
        self.open.insert("card", open);
    }

    fn cz_panels(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("panels");
        card(ui, t, "Panels & tabs", &mut open, |ui| {
            toggle_row(ui, t, "Show the tab panel", Some("Up Next / Lyrics / Chat / Visuals / Customize"), &mut s.show_tabs);
            toggle_row(ui, t, "Mini view", Some("Hides tabs and status bar (double-click the title bar)"), &mut s.compact_mode);
            toggle_row(ui, t, "Lyrics", None, &mut s.lyrics_enabled);
            toggle_row(ui, t, "Chat (Gemini)", None, &mut s.chatbot_enabled);
            toggle_row(ui, t, "Visuals tab", Some("Animated spectrum"), &mut s.show_visuals_tab);
            hint(ui, t, "With the tab panel off, use the tray menu → Customize to get back here.");
        });
        self.open.insert("panels", open);
    }

    fn cz_appearance(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("appearance");
        card(ui, t, "Appearance", &mut open, |ui| {
            hint(ui, t, "Accent colour");
            if let Some(h) = swatch_row(ui, &ACCENTS, &s.accent_color) {
                s.accent_color = h;
            }
            let r = ui.add(TextEdit::singleline(&mut self.hex_input).hint_text("Custom accent, e.g. #FF5500").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            self.focus_guard(&r, false);
            if enter {
                if let Some(c) = util::parse_hex(&self.hex_input) {
                    s.accent_color = util::to_hex(c);
                    self.hex_input.clear();
                }
            }
            ui.add_space(6.0);
            hint(ui, t, "Background colour");
            let cur = s.bg_color_override.clone().unwrap_or_else(|| BACKGROUNDS[0].into());
            if let Some(h) = swatch_row(ui, &BACKGROUNDS, &cur) {
                s.bg_color_override = Some(h);
            }
            ui.add_space(6.0);
            if let Some(k) = chips_row(ui, t, &[("dark", "Dark"), ("light", "Light")], &s.theme_mode) {
                s.theme_mode = k;
            }
            ui.add_space(6.0);
            let mut op = s.overlay_opacity * 100.0;
            if slider_row(ui, t, "Background opacity", &mut op, 20.0, 100.0, &|v| format!("{}%", v as i32)).0 {
                s.overlay_opacity = op / 100.0;
            }
            let mut cr = s.corner_radius as f32;
            if slider_row(ui, t, "Corner radius", &mut cr, 0.0, 32.0, &|v| format!("{}", v as i32)).0 {
                s.corner_radius = cr as i32;
            }
            let mut bw = s.border_width as f32;
            if slider_row(ui, t, "Border thickness", &mut bw, 0.0, 4.0, &|v| format!("{}", v as i32)).0 {
                s.border_width = bw as i32;
            }
            let mut ph = s.progress_bar_height as f32;
            if slider_row(ui, t, "Progress bar thickness", &mut ph, 3.0, 14.0, &|v| format!("{}", v as i32)).0 {
                s.progress_bar_height = ph as i32;
            }
            toggle_row(ui, t, "Ambient album-art glow", None, &mut s.ambient_glow);
        });
        self.open.insert("appearance", open);
    }

    fn cz_sound(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap) {
        let mut open = self.is_open("sound");
        card(ui, t, "Sound", &mut open, |ui| {
            if snap.caps.volume {
                let current = snap.track.as_ref().and_then(|x| x.volume).unwrap_or(50) as f32;
                let mut v = self.vol_drag.unwrap_or(current);
                let max = if s.music_source == "local" { 200.0 } else { 100.0 };
                let (changed, done) = slider_row(ui, t, "Volume", &mut v, 0.0, max, &|x| if x > 100.0 { format!("{}% boost", x as i32) } else { format!("{}%", x as i32) });
                if changed {
                    self.vol_drag = Some(v);
                }
                if done {
                    self.send(Cmd::SetVolume(v as u32));
                    self.vol_drag = None;
                }
            } else if snap.caps.volume_keys {
                hint(ui, t, "Volume follows Windows: scroll over the song card or use the volume hotkeys.");
            }
            ui.add_space(4.0);
            hint(ui, t, "Sound preset — system-wide, needs the free Equalizer APO");
            if let Some(k) = chips_row(ui, t, &eq::PRESETS, &s.eq_preset) {
                s.eq_preset = k.clone();
                self.send(Cmd::ApplyEq(k));
            }
            let msg = if !snap.eq_msg.is_empty() { snap.eq_msg.clone() } else if eq::installed() { "Equalizer APO detected.".to_string() } else { "Equalizer APO isn't installed.".to_string() };
            hint(ui, t, &msg);
        });
        self.open.insert("sound", open);
    }

    fn cz_discord(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("discord");
        card(ui, t, "Discord status", &mut open, |ui| {
            toggle_row(ui, t, "Show what I'm listening to", Some("\"Listening to Museek\" on your Discord profile"), &mut s.discord_enabled);
            toggle_row(ui, t, "Hide it while paused", None, &mut s.discord_hide_paused);
            if crate::discord::DEFAULT_APP_ID.is_empty() {
                hint(ui, t, "Discord application ID (create one free at discord.com/developers/applications):");
                let r = ui.add(TextEdit::singleline(&mut s.discord_app_id).hint_text("Paste the Application ID").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 6.0)));
                self.focus_guard(&r, false);
            }
            hint(ui, t, "Needs the Discord app open on this PC. Anyone who can see your profile can see the song.");
        });
        self.open.insert("discord", open);
    }

    fn cz_voice(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("voice");
        card(ui, t, "Voice commands", &mut open, |ui| {
            toggle_row(ui, t, "Voice commands", Some("Push to talk — nothing is recorded"), &mut s.voice_enabled);
            let key = s.hotkeys.get("voice").map(|c| pretty_key(c)).unwrap_or_else(|| "(not set)".into());
            hint(ui, t, &format!("Press {key}, then say a command."));
            if pill_button(ui, t, "Try it now", false).clicked() && s.voice_enabled {
                crate::voice::listen_once(self.tx.clone(), self.shared.clone(), ctx.clone(), self.store.clone());
            }
            ui.add_space(4.0);
            for (say, what) in crate::voice::PHRASES {
                ui.label(egui::RichText::new(format!("“{say}” — {what}")).size(10.5).color(t.fg_faint));
            }
            hint(ui, t, "If it says it can't listen, allow the microphone for desktop apps and turn on online speech recognition in Windows → Privacy & security.");
        });
        self.open.insert("voice", open);
    }

    fn cz_access(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("access");
        card(ui, t, "Accessibility", &mut open, |ui| {
            toggle_row(ui, t, "High contrast", Some("Black & white with a yellow accent and thick borders"), &mut s.high_contrast);
            toggle_row(ui, t, "Reduce motion", Some("No animated visualizer"), &mut s.reduce_motion);
            let mut pct = s.ui_scale * 100.0;
            let (changed, done) = slider_row(ui, t, "Text & interface size", &mut pct, 70.0, 160.0, &|v| format!("{}%", v as i32));
            let _ = changed;
            if done {
                let new = (pct / 100.0).clamp(0.7, 1.6);
                if (new - s.ui_scale).abs() > 0.004 {
                    // keep the same layout: the window grows / shrinks with the zoom (applied a couple of frames later)
                    self.pending_size = Some((Vec2::new(s.overlay_width as f32, s.overlay_height as f32), 3));
                    s.ui_scale = new;
                    ctx.request_repaint();
                }
            }
            hint(ui, t, "Use the hotkeys (or the command palette) to control Museek from the keyboard.");
        });
        self.open.insert("access", open);
    }

    fn cz_behaviour(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("behaviour");
        card(ui, t, "Behaviour", &mut open, |ui| {
            toggle_row(ui, t, "Always on top", None, &mut s.always_on_top);
            toggle_row(ui, t, "Scroll wheel changes volume", Some("Over the now-playing card"), &mut s.wheel_volume);
            toggle_row(ui, t, "Efficiency mode", Some("Lower priority + efficiency cores"), &mut s.efficiency_mode);
            toggle_row(ui, t, "Keyboard media keys", Some("Play / pause / next / previous keys. Restart Museek to apply"), &mut s.media_keys);
            toggle_row(ui, t, "Hide while a full-screen app is in front", Some("Games and full-screen videos"), &mut s.hide_in_fullscreen);
            toggle_row(ui, t, "Ignore window hotkeys in full-screen games", Some("Stops stray key presses locking or hiding it; play / pause still work"), &mut s.ignore_ui_hotkeys_in_games);
            toggle_row(ui, t, "Hide when nothing is playing", None, &mut s.auto_hide_when_idle);
            let mut auto = sys::autostart_enabled();
            if toggle_row(ui, t, "Start with Windows", None, &mut auto) {
                sys::set_autostart(auto);
            }
            let mut secs = (s.poll_interval_ms as f32 / 1000.0).round();
            if slider_row(ui, t, "Spotify refresh", &mut secs, 2.0, 15.0, &|v| format!("every {} s", v as i32)).1 {
                s.poll_interval_ms = (secs as u32) * 1000;
            }
            hint(ui, t, "Higher = less CPU and network. The progress bar still moves smoothly in between.");
        });
        self.open.insert("behaviour", open);
    }

    fn cz_hotkeys(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("hotkeys");
        card(ui, t, "Hotkeys", &mut open, |ui| {
            let names = [
                ("play_pause", "Play / pause"), ("next_track", "Next song"), ("previous_track", "Previous song"),
                ("toggle_overlay", "Show / hide overlay"), ("toggle_chatbot", "Chat"), ("toggle_lyrics", "Lyrics"),
                ("command_palette", "Command palette"), ("like_track", "Like song"), ("toggle_lock", "Lock"), ("voice", "Voice command"),
                ("volume_up", "Volume up"), ("volume_down", "Volume down"),
            ];
            for (key, label) in names {
                let combo = s.hotkeys.get(key).cloned().or_else(|| default_hotkeys().get(key).cloned()).unwrap_or_default();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
                text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, label, 11.0, t.fg_faint, false);
                let txt = pretty_key(&combo);
                let w = text_width(ui.painter(), &txt, 10.5, false) + 14.0;
                let kbd = Rect::from_center_size(Pos2::new(rect.right() - w / 2.0, rect.center().y), Vec2::new(w, 18.0));
                ui.painter().rect_filled(kbd, Rounding::same(4.0), t.card);
                ui.painter().rect_stroke(kbd, Rounding::same(4.0), Stroke::new(1.0_f32, t.card_border));
                text(ui.painter(), kbd.center(), Align2::CENTER_CENTER, &txt, 10.5, t.fg_dim, false);
            }
            hint(ui, t, "Edit them in settings.json (Hotkeys), then restart Museek.");
        });
        self.open.insert("hotkeys", open);
    }

    fn cz_updates(&mut self, ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap) {
        let mut open = self.is_open("updates");
        card(ui, t, "Updates & help", &mut open, |ui| {
            ui.label(egui::RichText::new(format!("Museek v{} (Rust)", updater::current_version())).size(12.0).color(t.fg_dim));
            toggle_row(ui, t, "Check for updates once a day", None, &mut s.update_check_enabled);
            if pill_button(ui, t, "Check for updates now", false).clicked() {
                self.send(Cmd::CheckUpdate(true));
            }
            if !snap.update_msg.is_empty() {
                hint(ui, t, &snap.update_msg);
            }
            if snap.update.is_some() {
                ui.add_space(4.0);
                if pill_button(ui, t, "Install update & restart", true).clicked() {
                    self.send(Cmd::InstallUpdate);
                }
            }
            ui.add_space(6.0);
            if pill_button(ui, t, "Copy diagnostics", false).clicked() {
                ctx.copy_text(crate::diag::report(s));
                self.toast("Diagnostics copied — paste them where you're asking for help");
            }
            if pill_button(ui, t, "What's new", false).clicked() {
                self.whats_new = Some(super::whatsnew::latest(2));
            }
            if pill_button(ui, t, "Replay the tour", false).clicked() {
                self.tour = Some(0);
            }
        });
        self.open.insert("updates", open);
    }

    fn cz_reset(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme) {
        let mut open = self.is_open("reset");
        card(ui, t, "Reset", &mut open, |ui| {
            let confirm = self.is_open("reset_confirm");
            if pill_button(ui, t, if confirm { "Click again to reset everything" } else { "Reset overlay to defaults" }, confirm).clicked() {
                if confirm {
                    let keep = (s.spotify_client_id.clone(), s.gemini_api_key_protected.clone(), s.music_source.clone(), s.welcome_done, s.show_sign_in_on_start);
                    *s = Settings::default();
                    (s.spotify_client_id, s.gemini_api_key_protected, s.music_source, s.welcome_done, s.show_sign_in_on_start) = keep;
                    self.open.insert("reset_confirm", false);
                } else {
                    self.open.insert("reset_confirm", true);
                }
            }
            hint(ui, t, "Your Spotify and Gemini credentials are kept.");
        });
        self.open.insert("reset", open);
    }
}

pub fn _unused(_c: &Context) {
    let _ = ViewportCommand::Close;
}
