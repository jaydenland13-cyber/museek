//! "What's new" — shown once after each update, listing what was added, improved and fixed.
//! Add a new `Release` at the TOP of RELEASES whenever you publish a version (the version number must match Cargo.toml).
use super::draw::*;
use super::theme::Theme;
use super::MuseekApp;
use crate::settings::Settings;
use eframe::egui::{Align2, Color32, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2};

pub struct Release {
    pub version: &'static str,
    pub added: &'static [&'static str],
    pub improved: &'static [&'static str],
    pub fixed: &'static [&'static str],
}

pub static RELEASES: &[Release] = &[
    Release {
        version: "1.9.0",
        added: &[
            "Volume boost: the built-in player now goes from 0 to 200%, with a soft limiter so loud songs stay clean.",
            "This \"What's new\" screen after every update.",
            "Tooltips on the player buttons, and the volume percentage shows whenever you change it.",
        ],
        improved: &[
            "The volume slider now follows how hearing works, so the quiet end has fine control.",
            "Quieter default volume.",
            "Helpful hints in the song card when nothing is playing.",
            "No intro tour at startup (you can replay it from Settings).",
        ],
        fixed: &["The built-in player was too loud and hard to adjust."],
    },
    Release {
        version: "1.8.0",
        added: &["Voice commands (push to talk, Ctrl+Alt+V): play, pause, next, volume, like, lock, hide and more."],
        improved: &["Locking the overlay no longer dims it; a small tip shows instead."],
        fixed: &[
            "The overlay is brought back if Windows minimises it.",
            "Window hotkeys are ignored while a full-screen game is in front, so stray keys can't lock or hide it.",
        ],
    },
    Release {
        version: "1.7.1",
        added: &[
            "Built-in player: your own music files plus free music from Audius.",
            "Spotify can play inside Museek (Premium), and an optional, unofficial native Spotify player.",
        ],
        improved: &["A calmer layout: fewer tabs, a cleaner song card, and volume and sound presets in Settings."],
        fixed: &[
            "The overlay no longer gets stuck or frozen after switching to a game.",
            "Starting the Spotify player no longer closes the app.",
        ],
    },
];

fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
}

fn newer(a: &str, b: &str) -> bool {
    let (x, y) = (parse(a), parse(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// The releases newer than `last_seen` (newest first, at most two).
pub fn since(last_seen: &str) -> Vec<&'static Release> {
    RELEASES.iter().filter(|r| last_seen.is_empty() || newer(r.version, last_seen)).take(2).collect()
}

pub fn latest(n: usize) -> Vec<&'static Release> {
    RELEASES.iter().take(n).collect()
}

fn section(ui: &mut Ui, label: &str, color: Color32, items: &[&str]) {
    if items.is_empty() {
        return;
    }
    ui.label(RichText::new(label).size(10.0).strong().color(color));
    for it in items {
        ui.label(RichText::new(format!("•  {it}")).size(12.0).color(Color32::from_gray(0xD0)));
    }
    ui.add_space(6.0);
}

impl MuseekApp {
    pub fn draw_whats_new(&mut self, ui: &mut Ui, s: &mut Settings, t: &Theme, full: Rect) {
        let list: Vec<&'static Release> = match &self.whats_new {
            Some(l) if !l.is_empty() => l.clone(),
            _ => return,
        };
        ui.interact(full, ui.id().with("wn-block"), Sense::click_and_drag()); // nothing underneath reacts
        let card = Rect::from_min_max(Pos2::new(full.left() + 16.0, full.top() + 44.0), Pos2::new(full.right() - 16.0, full.bottom() - 44.0));
        {
            let p = ui.painter();
            p.rect_filled(full, Rounding::same(t.radius), Color32::from_black_alpha(0xD9));
            p.rect_filled(card, Rounding::same(16.0), Color32::from_rgb(0x14, 0x1B, 0x2E));
            p.rect_stroke(card, Rounding::same(16.0), Stroke::new(1.0_f32, t.accent));
            text(p, Pos2::new(card.left() + 20.0, card.top() + 18.0), Align2::LEFT_TOP, &format!("What's new in {}", list[0].version), 19.0, Color32::WHITE, true);
        }
        let inner = Rect::from_min_max(Pos2::new(card.left() + 20.0, card.top() + 54.0), Pos2::new(card.right() - 14.0, card.bottom() - 64.0));
        ui.allocate_new_ui(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width((inner.width() - 12.0).max(120.0));
                for (i, rel) in list.iter().enumerate() {
                    if list.len() > 1 {
                        ui.label(RichText::new(format!("Version {}", rel.version)).size(12.5).strong().color(Color32::WHITE));
                        ui.add_space(2.0);
                    }
                    section(ui, "NEW", Color32::from_rgb(0x34, 0xD3, 0x99), rel.added);
                    section(ui, "IMPROVED", t.cyan, rel.improved);
                    section(ui, "FIXED", t.pink, rel.fixed);
                    if i + 1 < list.len() {
                        ui.add_space(10.0);
                    }
                }
            });
        });
        let btn = Rect::from_center_size(Pos2::new(card.center().x, card.bottom() - 32.0), Vec2::new(150.0, 34.0));
        let mut done = false;
        ui.allocate_new_ui(UiBuilder::new().max_rect(btn), |ui| {
            done = pill_button(ui, t, "Got it", true).clicked();
        });
        if done {
            s.last_seen_version = crate::updater::current_version().to_string();
            self.whats_new = None;
        }
    }
}
