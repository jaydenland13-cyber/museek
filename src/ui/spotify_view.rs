//! The Spotify version of the Player tab: status of the in-app player, search, liked songs and playlists.
use super::draw::*;
use super::theme::Theme;
use super::{MuseekApp, Snap};
use crate::hub::Cmd;
use crate::settings::Settings;
use eframe::egui::{self, Align2, Pos2, Rect, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2};

#[derive(Clone, Copy)]
enum BannerAct {
    Start,
    SignIn,
    TurnOn,
    NativeRetry,
}

fn banner(s: &Settings, snap: &Snap) -> Option<(String, bool, Option<(&'static str, BannerAct)>)> {
    // (message, is it good news?, optional button)
    if s.spotify_engine_kind() == "remote" {
        return Some(("Controlling Spotify on another device. Turn on “Play inside Museek” to listen here.".into(), false, Some(("Turn on", BannerAct::TurnOn))));
    }
    match snap.sp_player.as_str() {
        "native-idle" => Some(("Native player: it signs in to Spotify the first time you press play.".into(), false, None)),
        "native-login" => Some(("Signing in to Spotify… approve it in the browser window that opened.".into(), false, None)),
        "native-ready" => Some(("Playing with Museek's native player ✓".into(), true, None)),
        other if other.starts_with("native-error:") => Some((other[13..].to_string(), false, Some(("Retry", BannerAct::NativeRetry)))),
        "reauth" => Some(("Sign in to Spotify once more to allow playing inside Museek.".into(), false, Some(("Sign in again", BannerAct::SignIn)))),
        "idle" | "off" => Some(("Pick a song to play it right here in Museek.".into(), false, Some(("Start player", BannerAct::Start)))),
        "starting" if snap.sp_engine == "built-in" => Some(("Starting Museek's built-in player…".into(), false, Some(("Retry", BannerAct::Start)))),
        "starting" => Some(("Waiting for the player tab… if it asks, click the button on it once.".into(), false, Some(("Reopen tab", BannerAct::Start)))),
        "lost" => Some(("The player stopped. Start it again to keep playing here.".into(), false, Some(("Restart", BannerAct::Start)))),
        "ready" if snap.sp_engine == "built-in" => Some(("Playing inside Museek ✓  Nothing else needs to be open.".into(), true, None)),
        "ready" => Some(("Playing inside Museek ✓  Keep the player tab open (minimised is fine).".into(), true, None)),
        other if other.starts_with("error:") => Some((other[6..].to_string(), false, Some(("Retry", BannerAct::Start)))),
        _ => None,
    }
}

impl MuseekApp {
    pub fn tab_spotify(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let mut top = rect.top();

        // ---- in-app player status ----
        if let Some((msg, good, button)) = banner(s, snap) {
            let card = Rect::from_min_size(Pos2::new(rect.left(), top), Vec2::new(rect.width(), 40.0));
            {
                let p = ui.painter();
                p.rect_filled(card, Rounding::same(t.card_radius), if good { egui::Color32::from_rgba_unmultiplied(0x34, 0xD3, 0x99, 0x1C) } else { t.card });
                p.rect_stroke(card, Rounding::same(t.card_radius), Stroke::new(1.0_f32, if good { egui::Color32::from_rgb(0x34, 0xD3, 0x99) } else { t.card_border }));
            }
            let btn_w = button.map_or(0.0, |(label, _)| text_width(ui.painter(), label, 12.0, true) + 40.0);
            let galley = ui.painter().layout(msg, font(11.0), t.fg_dim, card.width() - 24.0 - btn_w);
            let gy = card.center().y - galley.size().y / 2.0;
            ui.painter().galley(Pos2::new(card.left() + 12.0, gy), galley, t.fg_dim);
            if let Some((label, act)) = button {
                let btn_rect = Rect::from_min_size(Pos2::new(card.right() - btn_w - 4.0, card.top() + 6.0), Vec2::new(btn_w, 28.0));
                let mut clicked = false;
                ui.allocate_new_ui(UiBuilder::new().max_rect(btn_rect), |ui| {
                    clicked = pill_button(ui, t, label, true).clicked();
                });
                if clicked {
                    match act {
                        BannerAct::Start => self.send(Cmd::SpStartPlayer),
                        BannerAct::SignIn => self.send(Cmd::SignIn),
                        BannerAct::TurnOn => {
                            s.spotify_in_app = true;
                            s.spotify_engine = "web".into();
                        }
                        BannerAct::NativeRetry => self.send(Cmd::NativeRetry),
                    }
                }
            }
            top += 48.0;
        }

        // ---- sections ----
        let chips = Rect::from_min_size(Pos2::new(rect.left(), top), Vec2::new(rect.width(), 28.0));
        let mut changed_view = false;
        ui.allocate_new_ui(UiBuilder::new().max_rect(chips), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (i, label) in ["Search", "Liked songs", "Playlists"].iter().enumerate() {
                    if chip(ui, t, label, self.player_view == i as u8).clicked() {
                        self.player_view = i as u8;
                        changed_view = true;
                    }
                }
            });
        });
        let _ = changed_view;
        let body = Rect::from_min_max(Pos2::new(rect.left(), top + 36.0), rect.right_bottom());
        if body.height() < 60.0 {
            return;
        }
        if self.player_view > 2 {
            self.player_view = 0;
        }
        match self.player_view {
            0 => self.sp_search_view(ui, t, snap, body),
            1 => self.sp_liked_view(ui, t, snap, body),
            _ => self.sp_playlists_view(ui, t, snap, body),
        }
    }

    fn sp_search_view(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        let row = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
        let width = rect.width();
        ui.allocate_new_ui(UiBuilder::new().max_rect(row), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let r = ui.add(TextEdit::singleline(&mut self.sp_search_input).hint_text("Search songs on Spotify…").desired_width((width - 90.0).max(80.0)).margin(Vec2::new(8.0, 5.0)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                self.focus_guard(&r, enter);
                if (pill_button(ui, t, "Search", true).clicked() || enter) && !self.sp_search_input.trim().is_empty() {
                    self.send(Cmd::SpSearch(self.sp_search_input.trim().to_string()));
                }
            });
        });
        if !snap.sp_msg.is_empty() {
            text(ui.painter(), Pos2::new(rect.left() + 2.0, rect.top() + 36.0), Align2::LEFT_TOP, &snap.sp_msg, 10.5, t.fg_dim, false);
        }
        let list = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 54.0), rect.right_bottom());
        if snap.sp_results.is_empty() {
            if snap.sp_msg.is_empty() {
                text(ui.painter(), Pos2::new(list.center().x, list.top() + 24.0), Align2::CENTER_TOP, "Search for a song, then click it to play.", 12.0, t.fg_faint, false);
            }
            return;
        }
        self.track_list(ui, t, &snap.sp_results, "", 10, snap, list, false);
    }

    fn sp_liked_view(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        if !self.sp_lib_requested {
            self.sp_lib_requested = true;
            self.send(Cmd::SpLoadLibrary);
        }
        if !snap.sp_msg.is_empty() {
            text(ui.painter(), Pos2::new(rect.left() + 2.0, rect.top()), Align2::LEFT_TOP, &snap.sp_msg, 10.5, t.fg_dim, false);
        }
        let list = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 18.0), rect.right_bottom());
        if snap.sp_liked.is_empty() {
            text(ui.painter(), Pos2::new(list.center().x, list.top() + 24.0), Align2::CENTER_TOP, "No liked songs yet (or still loading).", 12.0, t.fg_faint, false);
            return;
        }
        self.track_list(ui, t, &snap.sp_liked, "", 11, snap, list, false);
    }

    fn sp_playlists_view(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        if !self.sp_lib_requested {
            self.sp_lib_requested = true;
            self.send(Cmd::SpLoadLibrary);
        }

        // one playlist open: its songs, a back link and a play button
        if self.sp_in_playlist {
            let head = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
            let back = ui.interact(Rect::from_min_size(rect.min, Vec2::new(60.0, 28.0)), ui.id().with("sp-back"), Sense::click());
            text(ui.painter(), Pos2::new(rect.left() + 2.0, head.center().y), Align2::LEFT_CENTER, "◂ Back", 12.0, if back.hovered() { t.fg } else { t.accent }, true);
            text_fit(ui.painter(), Pos2::new(rect.left() + 64.0, head.center().y - 8.0), &snap.sp_open_name, 12.5, t.fg, true, rect.width() - 160.0);
            if back.clicked() {
                self.sp_in_playlist = false;
            }
            let uri = { let sh = crate::model::lock(&self.shared); sh.sp_open_uri.clone() };
            let play_rect = Rect::from_min_size(Pos2::new(rect.right() - 84.0, rect.top()), Vec2::new(84.0, 28.0));
            let mut clicked = false;
            ui.allocate_new_ui(UiBuilder::new().max_rect(play_rect), |ui| {
                clicked = pill_button(ui, t, "▶ Play", true).clicked();
            });
            if clicked {
                self.send(Cmd::SpPlayPlaylist(uri));
            }
            if !snap.sp_msg.is_empty() {
                text(ui.painter(), Pos2::new(rect.left() + 2.0, rect.top() + 34.0), Align2::LEFT_TOP, &snap.sp_msg, 10.5, t.fg_dim, false);
            }
            let list = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 54.0), rect.right_bottom());
            if !snap.sp_open.is_empty() {
                self.track_list(ui, t, &snap.sp_open, "", 12, snap, list, false);
            }
            return;
        }

        if snap.sp_playlists.is_empty() {
            text(ui.painter(), Pos2::new(rect.center().x, rect.top() + 24.0), Align2::CENTER_TOP, if snap.sp_msg.is_empty() { "No playlists yet (or still loading)." } else { snap.sp_msg.as_str() }, 12.0, t.fg_faint, false);
            return;
        }
        let mut open: Option<Cmd> = None;
        let mut play: Option<Cmd> = None;
        let row_h = 44.0;
        ui.allocate_new_ui(UiBuilder::new().max_rect(rect), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, snap.sp_playlists.len(), |ui, range| {
                for i in range {
                    let pl = &snap.sp_playlists[i];
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, row_h), Sense::click());
                    let play_btn = Rect::from_center_size(Pos2::new(r.right() - 24.0, r.center().y), Vec2::splat(30.0));
                    let pb = ui.interact(play_btn, ui.id().with(("sp-pl-play", i)), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r, Rounding::same(t.card_radius), if resp.hovered() { with_alpha(t.accent, 0x1A) } else { t.card });
                    p.rect_stroke(r, Rounding::same(t.card_radius), Stroke::new(1.0_f32, t.card_border));
                    text_fit(p, Pos2::new(r.left() + 14.0, r.top() + 6.0), &pl.name, 12.5, t.fg, true, r.width() - 80.0);
                    let sub = if pl.owner.is_empty() { format!("{} songs", pl.total) } else { format!("{} songs · {}", pl.total, pl.owner) };
                    text_fit(p, Pos2::new(r.left() + 14.0, r.top() + 24.0), &sub, 10.5, t.fg_faint, false, r.width() - 80.0);
                    gradient_circle(p, play_btn.center(), 12.0, t.accent, t.pink);
                    icon(p, Icon::Play, play_btn.center(), 11.0, egui::Color32::WHITE);
                    if pb.clicked() {
                        play = Some(Cmd::SpPlayPlaylist(pl.uri.clone()));
                    } else if resp.clicked() && !pb.hovered() {
                        open = Some(Cmd::SpOpenPlaylist { id: pl.id.clone(), name: pl.name.clone(), uri: pl.uri.clone() });
                    }
                }
            });
        });
        if let Some(c) = play {
            self.send(c);
        } else if let Some(c) = open {
            self.sp_in_playlist = true;
            self.send(c);
        }
    }
}
