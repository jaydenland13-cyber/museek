//! The built-in player's tab: your library, Discover (free online catalog) and favourites.
use super::draw::*;
use super::theme::Theme;
use super::{MuseekApp, Snap};
use crate::hub::Cmd;
use crate::model::LocalTrack;
use crate::settings::Settings;
use crate::util;
use eframe::egui::{self, Align2, Color32, Pos2, Rect, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2};
use std::collections::HashSet;

impl MuseekApp {
    pub fn tab_player(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        if s.music_source == "spotify" {
            self.tab_spotify(ui, s, t, snap, rect);
            return;
        }
        let chips = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
        ui.allocate_new_ui(UiBuilder::new().max_rect(chips), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (i, label) in ["My music", "Discover", "Favourites"].iter().enumerate() {
                    if chip(ui, t, label, self.player_view == i as u8).clicked() {
                        self.player_view = i as u8;
                    }
                }
            });
        });
        let body = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 36.0), rect.right_bottom());
        match self.player_view {
            0 => self.player_library(ui, t, snap, body),
            1 => self.player_discover(ui, t, snap, body),
            _ => self.player_favourites(ui, t, snap, body),
        }
    }

    fn player_library(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        let row = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
        ui.allocate_new_ui(UiBuilder::new().max_rect(row), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                if pill_button(ui, t, "+ Folder", true).clicked() {
                    self.send(Cmd::LocalAddFolder);
                }
                if pill_button(ui, t, "+ Files", false).clicked() {
                    self.send(Cmd::LocalAddFiles);
                }
                if pill_button(ui, t, "Play all", false).clicked() {
                    self.send(Cmd::LocalPlayAll(false));
                }
                if pill_button(ui, t, "Shuffle", false).clicked() {
                    self.send(Cmd::LocalPlayAll(true));
                }
            });
        });

        let fb = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + 34.0), Vec2::new(rect.width(), 28.0));
        let r = ui.put(fb, TextEdit::singleline(&mut self.player_filter).hint_text("Filter your music…").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 5.0)));
        self.focus_guard(&r, false);

        let msg = if snap.library_msg.is_empty() { format!("{} songs", snap.library.len()) } else { snap.library_msg.clone() };
        text(ui.painter(), Pos2::new(rect.left() + 2.0, rect.top() + 68.0), Align2::LEFT_TOP, &msg, 10.5, t.fg_faint, false);
        let list = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 86.0), rect.right_bottom());
        if snap.library.is_empty() {
            text(ui.painter(), Pos2::new(list.center().x, list.top() + 24.0), Align2::CENTER_TOP, "Your library is empty.", 13.0, t.fg_dim, true);
            text(ui.painter(), Pos2::new(list.center().x, list.top() + 46.0), Align2::CENTER_TOP, "Click “+ Folder” to add your music,", 11.5, t.fg_faint, false);
            text(ui.painter(), Pos2::new(list.center().x, list.top() + 62.0), Align2::CENTER_TOP, "or open Discover for free music.", 11.5, t.fg_faint, false);
            return;
        }
        let filter = self.player_filter.clone();
        self.track_list(ui, t, &snap.library, &filter, 0, snap, list, true);
    }

    fn player_discover(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        let row = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 28.0));
        let width = rect.width();
        ui.allocate_new_ui(UiBuilder::new().max_rect(row), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let r = ui.add(TextEdit::singleline(&mut self.discover_input).hint_text("Search free music…").desired_width((width - 168.0).max(80.0)).margin(Vec2::new(8.0, 5.0)));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                self.focus_guard(&r, enter);
                if (pill_button(ui, t, "Search", true).clicked() || enter) && !self.discover_input.trim().is_empty() {
                    self.send(Cmd::LocalSearch(self.discover_input.trim().to_string()));
                }
                if pill_button(ui, t, "Trending", false).clicked() {
                    self.send(Cmd::LocalTrending);
                }
            });
        });

        // first time here: show what's trending
        if snap.discover.is_empty() && snap.discover_msg.is_empty() {
            self.send(Cmd::LocalTrending);
        }

        let credit = Rect::from_min_size(Pos2::new(rect.left(), rect.top() + 36.0), Vec2::new(rect.width(), 16.0));
        let resp = ui.interact(credit, ui.id().with("audius-credit"), Sense::click());
        text(ui.painter(), credit.left_top() + Vec2::new(2.0, 1.0), Align2::LEFT_TOP, "Free music by independent artists via Audius — support them at audius.co", 10.0, if resp.hovered() { t.accent } else { t.fg_faint }, false);
        if resp.clicked() {
            let _ = webbrowser::open("https://audius.co");
        }
        if !snap.discover_msg.is_empty() {
            text(ui.painter(), Pos2::new(rect.left() + 2.0, rect.top() + 54.0), Align2::LEFT_TOP, &snap.discover_msg, 10.5, t.fg_dim, false);
        }
        let list = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 72.0), rect.right_bottom());
        self.track_list(ui, t, &snap.discover, "", 2, snap, list, false);
    }

    fn player_favourites(&mut self, ui: &mut Ui, t: &Theme, snap: &Snap, rect: Rect) {
        if snap.favorites.is_empty() {
            text(ui.painter(), Pos2::new(rect.center().x, rect.top() + 30.0), Align2::CENTER_TOP, "No favourites yet.", 13.0, t.fg_dim, true);
            text(ui.painter(), Pos2::new(rect.center().x, rect.top() + 52.0), Align2::CENTER_TOP, "Tap the heart on any song to keep it here.", 11.5, t.fg_faint, false);
            return;
        }
        self.track_list(ui, t, &snap.favorites, "", 1, snap, rect, false);
    }

    /// A scrolling list of songs. Click = play (the whole list becomes the queue), heart = favourite, right-click = remove.
    #[allow(clippy::too_many_arguments)]
    pub fn track_list(&mut self, ui: &mut Ui, t: &Theme, tracks: &[LocalTrack], filter: &str, list_id: u8, snap: &Snap, rect: Rect, removable: bool) {
        let needle = filter.trim().to_lowercase();
        let rows: Vec<&LocalTrack> = if needle.is_empty() {
            tracks.iter().collect()
        } else {
            tracks.iter().filter(|x| format!("{} {} {}", x.title, x.artist, x.album).to_lowercase().contains(&needle)).collect()
        };
        if rows.is_empty() {
            if !needle.is_empty() || list_id != 2 {
                text(ui.painter(), Pos2::new(rect.center().x, rect.top() + 24.0), Align2::CENTER_TOP, "No matches.", 12.0, t.fg_faint, false);
            }
            return;
        }
        let current_id = snap.track.as_ref().map(|x| x.id.clone());
        let sp = list_id >= 10; // 10.. = Spotify lists
        let fav_ids: HashSet<&str> = if sp { snap.sp_liked.iter().map(|x| x.id.as_str()).collect() } else { snap.favorites.iter().map(|x| x.id.as_str()).collect() };
        let row_h = 40.0;
        let mut action: Option<Cmd> = None;
        ui.allocate_new_ui(UiBuilder::new().max_rect(rect), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
                for i in range {
                    let tr = rows[i];
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, row_h), Sense::click());
                    let heart_rect = Rect::from_center_size(Pos2::new(r.right() - 20.0, r.center().y), Vec2::splat(26.0));
                    let heart = ui.interact(heart_rect, ui.id().with(("heart", list_id, i)), Sense::click());
                    let now = current_id.as_deref() == Some(tr.id.as_str());
                    let fav = fav_ids.contains(tr.id.as_str());
                    let p = ui.painter();
                    let bg = if now { with_alpha(t.accent, 0x30) } else if resp.hovered() { with_alpha(t.accent, 0x1A) } else { t.card };
                    p.rect_filled(r, Rounding::same(t.card_radius), bg);
                    p.rect_stroke(r, Rounding::same(t.card_radius), Stroke::new(1.0_f32, if now { t.accent } else { t.card_border }));
                    text(p, Pos2::new(r.left() + 14.0, r.center().y), Align2::CENTER_CENTER, if now { "♪" } else { "▸" }, 12.0, if now { t.accent } else { t.fg_faint }, false);
                    let right_pad = 78.0;
                    text_fit(p, Pos2::new(r.left() + 28.0, r.top() + 4.0), &tr.title, 12.5, if now { t.accent } else { t.fg }, true, r.width() - 28.0 - right_pad);
                    let sub = if tr.album.is_empty() { tr.artist.clone() } else { format!("{} · {}", tr.artist, tr.album) };
                    text_fit(p, Pos2::new(r.left() + 28.0, r.top() + 21.0), &sub, 10.5, t.fg_faint, false, r.width() - 28.0 - right_pad);
                    if tr.duration_ms > 0 {
                        text(p, Pos2::new(r.right() - 38.0, r.center().y), Align2::RIGHT_CENTER, &util::fmt_ms(tr.duration_ms), 10.5, t.fg_faint, false);
                    }
                    icon(p, if fav { Icon::HeartFill } else { Icon::Heart }, heart_rect.center(), 15.0, if fav { t.pink } else if heart.hovered() { t.fg } else { t.fg_faint });
                    if heart.clicked() {
                        action = Some(if sp { Cmd::SpSaved { id: tr.id.clone(), saved: !fav } } else { Cmd::LocalFavorite(tr.clone()) });
                    } else if resp.clicked() && !heart.hovered() {
                        action = Some(if sp { Cmd::SpPlay { list: list_id - 10, id: tr.id.clone() } } else { Cmd::LocalPlay { list: list_id, id: tr.id.clone() } });
                    }
                    if removable {
                        resp.context_menu(|ui| {
                            if ui.button("Remove from library").clicked() {
                                action = Some(Cmd::LocalRemove(tr.id.clone()));
                                ui.close_menu();
                            }
                        });
                    }
                }
            });
        });
        if let Some(c) = action {
            self.send(c);
        }
        let _ = Color32::WHITE;
    }
}
