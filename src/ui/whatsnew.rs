//! "What's new" — a welcome-style window shown once after each update, listing what was added, improved and fixed.
//! Add a new `Release` at the TOP of RELEASES whenever you publish a version (the version number must match Cargo.toml).
use super::draw::text;
use super::MuseekApp;
use crate::settings::Settings;
use eframe::egui::{self, Align2, Color32, Context, Pos2, Rect, RichText, ScrollArea, Ui, UiBuilder, Vec2};

pub struct Release {
    pub version: &'static str,
    pub added: &'static [&'static str],
    pub improved: &'static [&'static str],
    pub fixed: &'static [&'static str],
}

pub static RELEASES: &[Release] = &[
    Release {
        version: "1.10.0",
        added: &[
            "Discord status: show \"Listening to Museek\" and the song on your profile (off by default).",
            "Keyboard media keys: play / pause, next and previous.",
            "Drag music files or a whole folder onto the overlay to add them to your library.",
            "A \"Copy diagnostics\" button in Settings, for quick help when something goes wrong.",
            "This \"What's new\" window after every update.",
        ],
        improved: &[
            "The Spotify engine now closes itself after 5 idle minutes to free memory, and restarts when you press play.",
            "Lyrics are saved on your PC, so they appear instantly the next time and use no internet.",
            "The built-in player re-opens the sound device after a pause or when you change headphones.",
            "Messages float above the status bar instead of replacing it, and Settings shows a dot when an update is waiting.",
        ],
        fixed: &[],
    },
    Release {
        version: "1.9.0",
        added: &[
            "Volume boost: the built-in player now goes from 0 to 200%, with a soft limiter so loud songs stay clean.",
            "Tooltips on the player buttons, and the volume percentage shows whenever you change it.",
        ],
        improved: &[
            "The volume slider now follows how hearing works, so the quiet end has fine control.",
            "Quieter default volume, and helpful hints in the song card when nothing is playing.",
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
    ui.label(RichText::new(label).size(10.5).strong().color(color));
    for it in items {
        ui.label(RichText::new(format!("•  {it}")).size(12.5).color(Color32::from_gray(0xD6)));
    }
    ui.add_space(8.0);
}

const INK: Color32 = Color32::from_rgb(0x0F, 0x17, 0x2A);

impl MuseekApp {
    /// Opens the "What's new" window (after the welcome screen, if that is showing too).
    pub fn show_whats_new(&mut self, ctx: &Context, s: &mut Settings) {
        if self.welcome.is_some() {
            return;
        }
        let list: Vec<&'static Release> = match &self.whats_new {
            Some(l) if !l.is_empty() => l.clone(),
            _ => return,
        };
        let mut done = false;
        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let mut vb = egui::ViewportBuilder::default().with_title("Museek — What's new").with_inner_size([820.0, 520.0]).with_resizable(false);
        if let Some(m) = monitor {
            vb = vb.with_position([(m.x - 820.0) / 2.0, (m.y - 520.0) / 2.0]);
        }
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("museek-whatsnew"), vb, |ctx, _class| {
            egui::CentralPanel::default().frame(egui::Frame::none().fill(INK)).show(ctx, |ui| {
                let full = ui.max_rect();
                super::welcome::brand(ui, Rect::from_min_size(full.min, Vec2::new(280.0, full.height())));
                let area = Rect::from_min_max(Pos2::new(full.left() + 320.0, full.top() + 34.0), Pos2::new(full.right() - 40.0, full.bottom() - 30.0));
                text(ui.painter(), area.left_top(), Align2::LEFT_TOP, &format!("What's new in {}", list[0].version), 28.0, Color32::WHITE, true);
                text(ui.painter(), area.left_top() + Vec2::new(0.0, 40.0), Align2::LEFT_TOP, "Here's what changed since you last opened Museek.", 13.0, Color32::from_gray(0xA8), false);
                let inner = Rect::from_min_max(Pos2::new(area.left(), area.top() + 80.0), Pos2::new(area.right(), area.bottom() - 56.0));
                ui.allocate_new_ui(UiBuilder::new().max_rect(inner), |ui| {
                    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width((inner.width() - 14.0).max(160.0));
                        for (i, rel) in list.iter().enumerate() {
                            if list.len() > 1 {
                                ui.label(RichText::new(format!("Version {}", rel.version)).size(14.0).strong().color(Color32::WHITE));
                                ui.add_space(4.0);
                            }
                            section(ui, "NEW", Color32::from_rgb(0x34, 0xD3, 0x99), rel.added);
                            section(ui, "IMPROVED", Color32::from_rgb(0x06, 0xB6, 0xD4), rel.improved);
                            section(ui, "FIXED", Color32::from_rgb(0xEC, 0x48, 0x99), rel.fixed);
                            if i + 1 < list.len() {
                                ui.add_space(12.0);
                            }
                        }
                    });
                });
                if super::welcome::button(ui, Rect::from_min_size(Pos2::new(area.right() - 170.0, area.bottom() - 40.0), Vec2::new(170.0, 38.0)), "Let's go", true, "wn-go") {
                    done = true;
                }
            });
            if ctx.input(|i| i.viewport().close_requested()) {
                done = true;
            }
        });
        if done {
            s.last_seen_version = crate::updater::current_version().to_string();
            self.whats_new = None;
        }
    }
}
