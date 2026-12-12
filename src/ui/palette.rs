//! Command palette (Ctrl+Alt+P): type a command, a song or a question. Opens on demand and closes when it loses focus.
use super::draw::*;
use super::{MuseekApp, Snap, Tab};
use crate::hub::Cmd;
use crate::looks;
use crate::settings::Settings;
use crate::sys;
use eframe::egui::{self, Align2, Color32, Context, Pos2, Rect, Rounding, Sense, Stroke, TextEdit, Vec2};

pub struct Palette {
    pub query: String,
    pub sel: usize,
    pub was_focused: bool,
}

impl Palette {
    pub fn new() -> Self {
        Palette { query: String::new(), sel: 0, was_focused: false }
    }
}

pub enum Act {
    PlayPause,
    Next,
    Prev,
    Like,
    VolUp,
    VolDown,
    ToggleOverlay,
    Mini(bool),
    Customize,
    Lock,
    Pin,
    Tab(Tab),
    Look(&'static looks::Look),
    Accent(String),
    Theme(&'static str),
    HighContrast,
    ReduceMotion,
    Source(&'static str),
    Tour,
    CheckUpdate,
    Quit,
    Search(String),
    Mood(String),
    Ask(String),
    Volume(u32),
    Seek(u64),
    Voice,
}

struct Item {
    title: String,
    hint: &'static str,
    kw: &'static str,
    act: Act,
}

const ACCENTS: [(&str, &str); 8] = [("Purple", "#8B5CF6"), ("Cyan", "#06B6D4"), ("Pink", "#EC4899"), ("Green", "#1DB954"), ("Orange", "#F97316"), ("Blue", "#3B82F6"), ("Red", "#EF4444"), ("Yellow", "#EAB308")];

fn build_items(s: &Settings, snap: &Snap, query: &str) -> Vec<Item> {
    let it = |title: &str, hint: &'static str, kw: &'static str, act: Act| Item { title: title.to_string(), hint, kw, act };
    let mut all = vec![
        it("Play / pause", "Playback", "toggle resume stop", Act::PlayPause),
        it("Next song", "Playback", "skip forward", Act::Next),
        it("Previous song", "Playback", "back", Act::Prev),
    ];
    if snap.caps.like {
        all.push(it("Like / unlike this song", "Playback", "heart save favourite", Act::Like));
    }
    all.push(it("Volume up", "Playback", "louder", Act::VolUp));
    all.push(it("Volume down", "Playback", "quieter", Act::VolDown));
    all.push(it("Show / hide overlay", "Overlay", "toggle", Act::ToggleOverlay));
    all.push(it("Mini view", "Overlay", "compact small", Act::Mini(true)));
    all.push(it("Full view", "Overlay", "expand big", Act::Mini(false)));
    all.push(it("Customize…", "Overlay", "settings options", Act::Customize));
    all.push(it("Lock position (click-through)", "Overlay", "ghost", Act::Lock));
    all.push(it("Always on top: on / off", "Overlay", "pin float", Act::Pin));
    all.push(it("Open Player", "Tabs", "library music files discover", Act::Tab(Tab::Player)));
    all.push(it("Open Queue", "Tabs", "up next", Act::Tab(Tab::Queue)));
    all.push(it("Open Lyrics", "Tabs", "words", Act::Tab(Tab::Lyrics)));
    all.push(it("Open Chat", "Tabs", "gemini ask", Act::Tab(Tab::Chat)));
    all.push(it("Open Visuals", "Tabs", "volume equalizer eq", Act::Tab(Tab::Visuals)));
    for l in looks::ALL.iter() {
        all.push(Item { title: format!("Look: {}", l.name), hint: "Appearance", kw: "style theme design", act: Act::Look(l) });
    }
    for (name, hex) in ACCENTS {
        all.push(Item { title: format!("Accent: {name}"), hint: "Appearance", kw: "colour color", act: Act::Accent(hex.to_string()) });
    }
    all.push(it("Theme: dark", "Appearance", "", Act::Theme("dark")));
    all.push(it("Theme: light", "Appearance", "", Act::Theme("light")));
    all.push(it("High contrast: on / off", "Accessibility", "", Act::HighContrast));
    all.push(it("Reduce motion: on / off", "Accessibility", "animation", Act::ReduceMotion));
    all.push(it("Music source: Spotify", "Source", "", Act::Source("spotify")));
    all.push(it("Music source: Built-in player", "Source", "local files own library", Act::Source("local")));
    all.push(it("Music source: Apple Music / Windows media", "Source", "apple itunes youtube", Act::Source("windows")));
    all.push(it("Voice command (listen now)", "Tools", "speak talk microphone", Act::Voice));
    all.push(it("Replay the tour", "Tools", "help tutorial", Act::Tour));
    all.push(it("Check for updates", "Tools", "upgrade version", Act::CheckUpdate));
    all.push(it("Quit Museek", "App", "exit close", Act::Quit));
    let _ = s;

    let q = query.trim();
    let tokens: Vec<String> = q.to_lowercase().split_whitespace().map(|t| t.to_string()).collect();
    let mut out: Vec<Item> = if tokens.is_empty() {
        all.into_iter().take(9).collect()
    } else {
        let mut v: Vec<Item> = all
            .into_iter()
            .filter(|i| {
                let hay = format!("{} {} {}", i.title, i.hint, i.kw).to_lowercase();
                tokens.iter().all(|t| hay.contains(t.as_str()))
            })
            .collect();
        v.sort_by_key(|i| if i.title.to_lowercase().starts_with(&tokens[0]) { 0 } else { 1 });
        v
    };

    if !q.is_empty() {
        let lower = q.to_lowercase();
        if let Some(n) = lower.strip_prefix("volume ").and_then(|v| v.trim().parse::<u32>().ok()) {
            if snap.caps.volume {
                out.insert(0, Item { title: format!("Set volume to {}%", n.min(100)), hint: "Playback", kw: "", act: Act::Volume(n.min(100)) });
            }
        }
        if let Some((m, sec)) = lower.strip_prefix("seek ").and_then(|v| v.trim().split_once(':')) {
            if let (Ok(m), Ok(sec)) = (m.parse::<u64>(), sec.parse::<u64>()) {
                out.insert(0, Item { title: format!("Jump to {m}:{sec:02}"), hint: "Playback", kw: "", act: Act::Seek((m * 60 + sec) * 1000) });
            }
        }
        if let Some(h) = lower.strip_prefix("accent ").map(|h| h.trim().trim_start_matches('#').to_string()).filter(|h| h.len() == 6) {
            out.insert(0, Item { title: format!("Set accent colour #{}", h.to_uppercase()), hint: "Appearance", kw: "", act: Act::Accent(format!("#{}", h.to_uppercase())) });
        }
        out.push(Item { title: format!("Play something: {q}"), hint: "Chatbot picks songs", kw: "", act: Act::Mood(q.to_string()) });
        if snap.caps.search {
            out.push(Item { title: format!("Search & play: {q}"), hint: "Spotify", kw: "", act: Act::Search(q.to_string()) });
        }
        if s.chatbot_enabled {
            out.push(Item { title: format!("Ask the chatbot: {q}"), hint: "Chat", kw: "", act: Act::Ask(q.to_string()) });
        }
    }
    out.truncate(9);
    out
}

impl MuseekApp {
    pub fn show_palette(&mut self, ctx: &Context, s: &mut Settings, snap: &Snap) {
        let Some(mut pal) = self.palette.take() else { return };
        let mut chosen: Option<Idx> = None;
        let mut close = false;

        let monitor = ctx.input(|i| i.viewport().monitor_size);
        let mut vb = egui::ViewportBuilder::default()
            .with_title("Museek — Command palette")
            .with_inner_size([580.0, 440.0])
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false);
        if let Some(m) = monitor {
            vb = vb.with_position([(m.x - 580.0) / 2.0, m.y * 0.16]);
        }

        let items = build_items(s, snap, &pal.query);
        pal.sel = pal.sel.min(items.len().saturating_sub(1));

        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("museek-palette"), vb, |ctx, _class| {
            let (down, up, enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if down && !items.is_empty() {
                pal.sel = (pal.sel + 1) % items.len();
            }
            if up && !items.is_empty() {
                pal.sel = (pal.sel + items.len() - 1) % items.len();
            }

            egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::from_rgb(0x0F, 0x17, 0x2A)).stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x8B, 0x5C, 0xF6)))).show(ctx, |ui| {
                let full = ui.max_rect().shrink(14.0);
                let input = Rect::from_min_size(full.min, Vec2::new(full.width(), 40.0));
                ui.painter().rect_filled(input, Rounding::same(12.0), Color32::from_white_alpha(0x14));
                let resp = ui.put(input, TextEdit::singleline(&mut pal.query).hint_text("Type a command, a song or a question").desired_width(f32::INFINITY).margin(Vec2::new(12.0, 10.0)).frame(false).font(egui::FontId::proportional(15.0)));
                if !resp.has_focus() {
                    resp.request_focus();
                }
                if resp.changed() {
                    pal.sel = 0;
                }
                text(ui.painter(), Pos2::new(full.left() + 4.0, input.bottom() + 8.0), Align2::LEFT_TOP, "↑ ↓ choose   ·   Enter run   ·   Esc close", 10.5, Color32::from_gray(0x94), false);

                let mut y = input.bottom() + 30.0;
                for (i, item) in items.iter().enumerate() {
                    let row = Rect::from_min_size(Pos2::new(full.left(), y), Vec2::new(full.width(), 34.0));
                    let r = ui.interact(row, ui.id().with(("pal", i)), Sense::click());
                    if r.hovered() {
                        pal.sel = i;
                    }
                    if pal.sel == i {
                        ui.painter().rect_filled(row, Rounding::same(10.0), Color32::from_rgba_unmultiplied(0x8B, 0x5C, 0xF6, 0x40));
                    }
                    text_fit(ui.painter(), Pos2::new(row.left() + 12.0, row.top() + 8.0), &item.title, 13.5, Color32::WHITE, false, row.width() - 170.0);
                    text(ui.painter(), Pos2::new(row.right() - 12.0, row.center().y), Align2::RIGHT_CENTER, item.hint, 11.0, Color32::from_gray(0x94), false);
                    if r.clicked() {
                        chosen = Some(i.into());
                    }
                    y += 36.0;
                }
            });

            if enter && !items.is_empty() {
                chosen = Some(pal.sel.into());
            }
            if esc {
                close = true;
            }
            let focused = ctx.input(|i| i.viewport().focused);
            if focused == Some(true) {
                pal.was_focused = true;
            } else if focused == Some(false) && pal.was_focused {
                close = true;
            }
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
        });

        if let Some(idx) = chosen {
            if let Some(item) = build_items(s, snap, &pal.query).into_iter().nth(idx.0) {
                self.run_act(ctx, s, item.act);
            }
            close = true;
        }
        if !close {
            self.palette = Some(pal);
        }
    }

    fn run_act(&mut self, ctx: &Context, s: &mut Settings, act: Act) {
        match act {
            Act::PlayPause => self.send(Cmd::PlayPause),
            Act::Next => self.send(Cmd::Next),
            Act::Prev => self.send(Cmd::Prev),
            Act::Like => self.send(Cmd::ToggleLike),
            Act::VolUp => self.send(Cmd::VolumeStep(s.volume_step as i32)),
            Act::VolDown => self.send(Cmd::VolumeStep(-(s.volume_step as i32))),
            Act::ToggleOverlay => sys::set_visible(sys::is_hidden()),
            Act::Mini(on) => {
                s.compact_mode = on;
                if !on {
                    s.show_tabs = true;
                }
            }
            Act::Customize => {
                s.compact_mode = false;
                s.show_tabs = true;
                self.tab = Tab::Customize;
            }
            Act::Lock => sys::set_locked(!sys::is_locked(), "command palette"),
            Act::Pin => s.always_on_top = !s.always_on_top,
            Act::Tab(t) => {
                s.compact_mode = false;
                s.show_tabs = true;
                if t == Tab::Lyrics {
                    self.send(Cmd::NeedLyrics);
                }
                self.tab = t;
            }
            Act::Look(l) => {
                self.look_undo = Some(looks::Snapshot::capture(s));
                looks::apply(s, l);
            }
            Act::Accent(h) => s.accent_color = h,
            Act::Theme(t) => s.theme_mode = t.into(),
            Act::HighContrast => s.high_contrast = !s.high_contrast,
            Act::ReduceMotion => s.reduce_motion = !s.reduce_motion,
            Act::Source(src) => {
                if src == "local" {
                    self.tab = Tab::Player;
                }
                s.music_source = src.into();
                self.commit(s);
                self.send(Cmd::SourceChanged);
            }
            Act::Tour => self.tour = Some(0),
            Act::CheckUpdate => self.send(Cmd::CheckUpdate(true)),
            Act::Quit => {
                self.store.write_now();
                std::process::exit(0);
            }
            Act::Search(q) => self.send(Cmd::SearchPlay(q)),
            Act::Mood(q) => {
                s.compact_mode = false;
                s.show_tabs = true;
                self.tab = Tab::Chat;
                self.send(Cmd::Chat(format!("mood: {q}")));
            }
            Act::Ask(q) => {
                s.compact_mode = false;
                s.show_tabs = true;
                self.tab = Tab::Chat;
                self.send(Cmd::Chat(q));
            }
            Act::Volume(v) => self.send(Cmd::SetVolume(v)),
            Act::Seek(ms) => self.send(Cmd::Seek(ms)),
            Act::Voice => crate::voice::listen_once(self.tx.clone(), self.shared.clone(), ctx.clone(), self.store.clone()),
        }
        ctx.request_repaint();
    }
}

/// `chosen` stores the row index; this tiny wrapper keeps the closure free of the (non-Clone) `Act` values.
pub struct Idx(pub usize);
impl From<usize> for Idx {
    fn from(v: usize) -> Self {
        Idx(v)
    }
}
