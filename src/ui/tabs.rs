//! Tab bodies: Up Next, Lyrics, Chat and Visuals.
use super::draw::*;
use super::main_view::position_ms;
use super::theme::Theme;
use super::{MuseekApp, Snap};
use crate::hub::Cmd;
use crate::model::Lyrics;
use crate::settings::Settings;
use crate::{eq, sys, util};
use eframe::egui::{self, Align, Align2, Color32, Context, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2};

impl MuseekApp {
    /// Text boxes need keyboard focus; the overlay normally never takes it (so it can't steal focus from your game).
    pub fn focus_guard(&mut self, resp: &egui::Response, keep: bool) {
        if resp.gained_focus() || resp.clicked() {
            sys::allow_focus(true);
            self.typing = true;
        }
        if resp.lost_focus() && !keep {
            sys::allow_focus(false);
            self.typing = false;
        }
    }

    // =============================================================================== Up Next ====
    pub fn tab_queue(&mut self, ui: &mut Ui, _s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let mut top = rect.top();
        if snap.caps.search {
            let input = Rect::from_min_size(rect.min, Vec2::new(rect.width() - 76.0, 32.0));
            let resp = ui.put(input, TextEdit::singleline(&mut self.queue_input).hint_text("Search for a song to add…").desired_width(f32::INFINITY).margin(Vec2::new(8.0, 7.0)));
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            self.focus_guard(&resp, false);
            let btn = Rect::from_min_size(Pos2::new(input.right() + 8.0, top + 2.0), Vec2::new(68.0, 28.0));
            let add = ui.interact(btn, ui.id().with("queue-add"), Sense::click());
            let p = ui.painter();
            p.rect_filled(btn, Rounding::same(t.control_radius.min(14.0)), if add.hovered() { lerp(t.accent, Color32::WHITE, 0.12) } else { t.accent });
            text(p, btn.center(), Align2::CENTER_CENTER, "+ Add", 12.0, t.on_accent(), true);
            if (add.clicked() || enter) && !self.queue_input.trim().is_empty() {
                let q = std::mem::take(&mut self.queue_input);
                self.send(Cmd::AddToQueue(q));
            }
            top += 44.0;
        }

        if !snap.caps.queue {
            text(ui.painter(), Pos2::new(rect.center().x, top + 30.0), Align2::CENTER_TOP, "Your music app doesn't share its queue with Museek.", 12.0, t.fg_faint, false);
            text(ui.painter(), Pos2::new(rect.center().x, top + 50.0), Align2::CENTER_TOP, "Use it to see what's next.", 12.0, t.fg_faint, false);
            return;
        }
        text(ui.painter(), Pos2::new(rect.left() + 2.0, top), Align2::LEFT_TOP, "PLAYING NEXT", 10.5, t.fg_faint, true);
        let list = Rect::from_min_max(Pos2::new(rect.left(), top + 20.0), rect.right_bottom());
        if snap.queue.is_empty() {
            text(ui.painter(), Pos2::new(list.center().x, list.top() + 24.0), Align2::CENTER_TOP, "The queue is empty.", 12.0, t.fg_faint, false);
            return;
        }
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, q) in snap.queue.iter().enumerate() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, 46.0), Sense::hover());
                    let p = ui.painter();
                    let card = Rect::from_min_max(r.min, Pos2::new(r.right(), r.bottom() - 4.0));
                    p.rect_filled(card, Rounding::same(t.card_radius), t.card);
                    p.rect_stroke(card, Rounding::same(t.card_radius), Stroke::new(1.0_f32, t.card_border));
                    text(p, Pos2::new(card.left() + 12.0, card.center().y), Align2::LEFT_CENTER, &format!("{}", i + 1), 11.0, t.fg_faint, false);
                    let right_pad = 44.0;
                    text_fit(p, Pos2::new(card.left() + 34.0, card.top() + 6.0), &q.title, 12.5, t.fg, true, card.width() - 34.0 - right_pad);
                    text_fit(p, Pos2::new(card.left() + 34.0, card.top() + 23.0), &q.artist, 10.5, t.fg_faint, false, card.width() - 34.0 - right_pad);
                    text(p, Pos2::new(card.right() - 10.0, card.center().y), Align2::RIGHT_CENTER, &util::fmt_ms(q.duration_ms), 11.0, t.fg_faint, false);
                }
            });
        });
    }

    // ================================================================================ Lyrics ====
    pub fn tab_lyrics(&mut self, ui: &mut Ui, _s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let p = ui.painter().clone();
        text(&p, Pos2::new(rect.left() + 2.0, rect.top() + 2.0), Align2::LEFT_TOP, "♪ Auto-synced lyrics", 12.0, t.pink, false);
        let tog = Rect::from_min_size(Pos2::new(rect.right() - 118.0, rect.top()), Vec2::new(118.0, 22.0));
        let resp = ui.interact(tog, ui.id().with("lyr-auto"), Sense::click());
        p.rect_filled(tog, Rounding::same(11.0), if self.lyrics_auto { t.accent } else { t.card });
        text(&p, tog.center(), Align2::CENTER_CENTER, if self.lyrics_auto { "Auto-scroll: ON" } else { "Auto-scroll: OFF" }, 10.0, if self.lyrics_auto { t.on_accent() } else { t.fg_dim }, true);
        if resp.clicked() {
            self.lyrics_auto = !self.lyrics_auto;
        }

        let area = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 30.0), rect.right_bottom());
        let centre = |msg: &str| {
            text(&p, Pos2::new(area.center().x, area.top() + 40.0), Align2::CENTER_TOP, msg, 12.0, t.fg_faint, false);
        };
        let Some(track) = &snap.track else {
            centre("Nothing playing.");
            return;
        };
        match &snap.lyrics {
            Lyrics::Idle | Lyrics::Loading => centre("Looking for lyrics…"),
            Lyrics::NotFound => centre("No synced lyrics found for this track."),
            Lyrics::Lines(lines) => {
                let pos = position_ms(track, snap.polled_at) as f64 / 1000.0;
                let idx = lines.iter().rposition(|(ts, _)| *ts <= pos);
                let changed = idx != self.lyric_idx;
                self.lyric_idx = idx;
                let mut seek_to: Option<f64> = None;
                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(area), |ui| {
                    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.add_space(area.height() / 3.0);
                        let wrap_w = area.width() - 16.0;
                        for (i, (ts, line)) in lines.iter().enumerate() {
                            let current = Some(i) == idx;
                            let (size, color) = if current { (16.0, t.cyan) } else { (14.0, with_alpha(t.fg_dim, 0x99)) };
                            let galley = ui.painter().layout(line.clone(), if current { bold_font(size) } else { font(size) }, color, wrap_w);
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(area.width() - 8.0, galley.size().y + 12.0), Sense::click());
                            let pos = Pos2::new(r.center().x - galley.size().x / 2.0, r.top() + 6.0);
                            ui.painter().galley(pos, galley, color);
                            if resp.clicked() {
                                seek_to = Some(*ts);
                            }
                            if current && changed && self.lyrics_auto {
                                ui.scroll_to_rect(r, Some(Align::Center));
                            }
                        }
                        ui.add_space(area.height() / 2.0);
                    });
                });
                if let Some(ts) = seek_to {
                    self.send(Cmd::Seek((ts * 1000.0) as u64));
                }
            }
        }
    }

    // =================================================================================== Chat ====
    pub fn tab_chat(&mut self, ui: &mut Ui, _s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let input_h = 34.0;
        let log = Rect::from_min_max(rect.min, Pos2::new(rect.right(), rect.bottom() - input_h - 8.0));
        let p = ui.painter().clone();
        p.rect_filled(log, Rounding::same(t.card_radius + 2.0), t.card);
        p.rect_stroke(log, Rounding::same(t.card_radius + 2.0), Stroke::new(1.0_f32, t.card_border));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(log.shrink(10.0)), |ui| {
            ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if snap.chat.is_empty() {
                    ui.label(RichText::new("Ask me anything about the song, the artist, or for recommendations.\n\nTry “play something chill” (Spotify) — Gemini picks songs and queues them.").size(12.5).color(t.fg_faint));
                }
                for line in &snap.chat {
                    let color = if line.starts_with("You:") { t.accent } else { t.fg };
                    ui.label(RichText::new(line).size(12.5).color(color));
                    ui.add_space(6.0);
                }
            });
        });

        let input = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - input_h), rect.right_bottom());
        let resp = ui.put(input, TextEdit::singleline(&mut self.chat_input).hint_text("Ask Museek…  (Enter to send)").desired_width(f32::INFINITY).margin(Vec2::new(10.0, 8.0)));
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        self.focus_guard(&resp, enter);
        if enter {
            let text = std::mem::take(&mut self.chat_input);
            if !text.trim().is_empty() {
                self.send(Cmd::Chat(text));
            }
            resp.request_focus();
        }
    }

    // ================================================================================ Visuals ====
    pub fn tab_visuals(&mut self, _ctx: &Context, ui: &mut Ui, s: &mut Settings, t: &Theme, snap: &Snap, rect: Rect) {
        let playing = snap.track.as_ref().map_or(false, |x| x.playing);

        // spectrum (decorative: Spotify doesn't expose live audio, and neither does Windows)
        let card = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 100.0));
        let p = ui.painter().clone();
        p.rect_filled(card, Rounding::same(t.card_radius + 2.0), Color32::from_rgba_unmultiplied(0x02, 0x06, 0x17, 0x99));
        p.rect_stroke(card, Rounding::same(t.card_radius + 2.0), Stroke::new(1.0_f32, t.card_border));
        text(&p, Pos2::new(card.left() + 12.0, card.top() + 8.0), Align2::LEFT_TOP, "Animated spectrum", 12.0, Color32::WHITE, true);
        text(&p, Pos2::new(card.right() - 12.0, card.top() + 10.0), Align2::RIGHT_TOP, "decorative", 10.0, Color32::from_gray(0x94), false);

        let bars = self.viz.len();
        for i in 0..bars {
            let target = if playing && !s.reduce_motion {
                self.viz_seed ^= self.viz_seed << 13;
                self.viz_seed ^= self.viz_seed >> 17;
                self.viz_seed ^= self.viz_seed << 5;
                0.12 + (self.viz_seed % 1000) as f32 / 1000.0 * 0.85
            } else {
                0.05
            };
            self.viz[i] += (target - self.viz[i]) * 0.4;
        }
        let inner = Rect::from_min_max(Pos2::new(card.left() + 12.0, card.top() + 30.0), Pos2::new(card.right() - 12.0, card.bottom() - 10.0));
        let gap = 3.0;
        let bw = ((inner.width() - gap * (bars as f32 - 1.0)) / bars as f32).max(1.0);
        for (i, v) in self.viz.iter().enumerate() {
            let h = (inner.height() * v.clamp(0.05, 1.0)).max(3.0);
            let x = inner.left() + i as f32 * (bw + gap);
            let bar = Rect::from_min_max(Pos2::new(x, inner.bottom() - h), Pos2::new(x + bw, inner.bottom()));
            p.rect_filled(bar, Rounding::same(2.0), lerp(t.cyan, t.accent, 1.0 - *v));
        }

        let mut y = card.bottom() + 12.0;

        // volume (Spotify)
        if snap.caps.volume {
            let current = snap.track.as_ref().and_then(|x| x.volume).unwrap_or(50) as f32;
            let mut v = self.vol_drag.unwrap_or(current);
            let row = Rect::from_min_size(Pos2::new(rect.left(), y), Vec2::new(rect.width(), 56.0));
            p.rect_filled(row, Rounding::same(t.card_radius), t.card);
            p.rect_stroke(row, Rounding::same(t.card_radius), Stroke::new(1.0_f32, t.card_border));
            text(&p, Pos2::new(row.left() + 14.0, row.top() + 10.0), Align2::LEFT_TOP, "Volume", 12.0, t.fg_dim, false);
            text(&p, Pos2::new(row.right() - 14.0, row.top() + 10.0), Align2::RIGHT_TOP, &format!("{}%", v as u32), 12.0, t.accent, true);
            let slot = Rect::from_min_size(Pos2::new(row.left() + 10.0, row.top() + 28.0), Vec2::new(row.width() - 20.0, 20.0));
            let (mut changed, mut done) = (false, false);
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(slot), |ui| {
                let r = slider(ui, t, &mut v, 0.0, 100.0, slot.width());
                changed = r.0;
                done = r.1;
            });
            if changed {
                self.vol_drag = Some(v);
            }
            if done {
                self.send(Cmd::SetVolume(v as u32));
                self.vol_drag = None;
            }
            y = row.bottom() + 10.0;
        }

        // sound presets (system-wide, through Equalizer APO)
        let eq_rect = Rect::from_min_max(Pos2::new(rect.left(), y), rect.right_bottom());
        let ep = ui.painter().clone();
        text(&ep, Pos2::new(eq_rect.left() + 2.0, eq_rect.top()), Align2::LEFT_TOP, "Sound preset", 12.0, t.fg_dim, false);
        text(&ep, Pos2::new(eq_rect.right() - 2.0, eq_rect.top() + 2.0), Align2::RIGHT_TOP, "system-wide · Equalizer APO", 10.0, t.fg_faint, false);
        let chips = Rect::from_min_max(Pos2::new(eq_rect.left(), eq_rect.top() + 22.0), eq_rect.right_bottom());
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(chips), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (key, label) in eq::PRESETS {
                    if chip(ui, t, label, s.eq_preset == key).clicked() {
                        s.eq_preset = key.into();
                        self.send(Cmd::ApplyEq(key.into()));
                    }
                }
            });
        });
        let msg = if !snap.eq_msg.is_empty() { snap.eq_msg.clone() } else if eq::installed() { "Equalizer APO detected — pick a preset.".to_string() } else { "Needs the free Equalizer APO app to change the sound.".to_string() };
        ep.galley(Pos2::new(eq_rect.left() + 2.0, eq_rect.top() + 84.0), ep.layout(msg, font(10.5), t.fg_faint, eq_rect.width() - 4.0), t.fg_faint);
    }
}
