//! The egui user interface. One main viewport (the overlay) plus short-lived viewports for the welcome screen and the
//! command palette. The UI thread is the only writer of settings: each frame it works on a copy and writes it back if
//! it changed, so there are no lost updates and no lock is ever held while drawing.
pub mod customize;
pub mod draw;
pub mod main_view;
pub mod palette;
pub mod player;
pub mod spotify_view;
pub mod tabs;
pub mod theme;
pub mod welcome;
pub mod whatsnew;

use crate::hub::Cmd;
use crate::model::*;
use crate::settings::{Settings, Store};
use crate::{looks, sys, util};
use eframe::egui::{self, Pos2, Vec2};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};
use theme::Theme;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Player,
    Queue,
    Lyrics,
    Chat,
    Visuals,
    Customize,
}

/// A copy of everything the UI needs from the shared state (taken once per frame; the lock is not held while drawing).
pub struct Snap {
    pub track: Option<Track>,
    pub polled_at: Instant,
    pub queue: Vec<QueueItem>,
    pub caps: Caps,
    pub status: String,
    pub connected: bool,
    pub liked: bool,
    pub lyrics: Lyrics,
    pub chat: Vec<String>,
    pub toast: Option<String>,
    pub art_rev: u64,
    pub user_name: Option<String>,
    pub signin_busy: bool,
    pub signin_msg: String,
    pub update: Option<crate::updater::UpdateInfo>,
    pub update_msg: String,
    pub eq_msg: String,
    pub library: Arc<Vec<LocalTrack>>,
    pub favorites: Arc<Vec<LocalTrack>>,
    pub discover: Arc<Vec<LocalTrack>>,
    pub discover_msg: String,
    pub library_msg: String,
    pub sp_results: Arc<Vec<LocalTrack>>,
    pub sp_liked: Arc<Vec<LocalTrack>>,
    pub sp_open: Arc<Vec<LocalTrack>>,
    pub sp_playlists: Arc<Vec<SpPlaylist>>,
    pub sp_open_name: String,
    pub sp_msg: String,
    pub sp_player: String,
    pub sp_engine: String,
}

pub struct ResizeDrag {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
    pub start: egui::Rect,
    pub start_ptr: Pos2,
}

pub struct MuseekApp {
    pub store: Arc<Store>,
    pub shared: SharedRef,
    pub tx: Sender<Cmd>,
    pub tab: Tab,
    pub art_tex: Option<egui::TextureHandle>,
    pub art_rev: u64,
    pub glow: [u8; 3],
    pub resize: Option<ResizeDrag>,
    pub queue_input: String,
    pub chat_input: String,
    pub hex_input: String,
    pub client_id_input: String,
    pub gemini_input: String,
    pub filter_input: String,
    pub open: HashMap<&'static str, bool>,
    pub look_undo: Option<looks::Snapshot>,
    pub viz: Vec<f32>,
    pub viz_seed: u32,
    pub tour: Option<usize>,
    pub welcome: Option<welcome::Welcome>,
    pub palette: Option<palette::Palette>,
    pub lyrics_auto: bool,
    pub lyric_idx: Option<usize>,
    pub lyrics_requested_for: String,
    pub last_wheel: Instant,
    pub frames: u64,
    pub zoom_applied: f32,
    pub topmost_applied: Option<bool>,
    pub efficiency_applied: Option<bool>,
    pub typing: bool,
    pub chat_len_seen: usize,
    pub vol_drag: Option<f32>,
    pub pending_size: Option<(Vec2, u8)>,
    pub lock_applied: Option<bool>,
    pub fg_seen: u64,
    pub native_confirm: bool,
    pub whats_new: Option<Vec<&'static whatsnew::Release>>,
    pub hide_applied: Option<bool>,
    pub player_view: u8,
    pub player_filter: String,
    pub discover_input: String,
    pub sp_search_input: String,
    pub sp_lib_requested: bool,
    pub sp_in_playlist: bool,
    _hotkeys: Option<GlobalHotKeyManager>,
    _tray: Option<TrayIcon>,
}

impl MuseekApp {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Arc<Store>) -> Self {
        let ctx = cc.egui_ctx.clone();
        setup_fonts(&ctx);
        let shared: SharedRef = Arc::new(std::sync::Mutex::new(Shared::new()));
        let tx = crate::hub::spawn(store.clone(), shared.clone(), ctx.clone());

        let (zoom, first_run, show_welcome, update_daily, tray_ok) = {
            let s = store.lock();
            let first = !s.welcome_done || s.music_source.is_empty();
            let daily = s.update_check_enabled
                && !(if s.update_check_url.is_empty() { crate::updater::DEFAULT_UPDATE_URL } else { s.update_check_url.as_str() }).is_empty()
                && util::now_unix() - s.last_update_check_ticks > 24 * 3600;
            (s.ui_scale, first, first || s.show_sign_in_on_start, daily, true)
        };
        ctx.set_zoom_factor(zoom);
        {
            let c = ctx.clone();
            sys::set_repaint_hook(Box::new(move || c.request_repaint()));
        }

        let hotkeys = setup_hotkeys(&store, &shared, &tx, &ctx);
        let tray = if tray_ok { setup_tray(&store, &shared, &tx, &ctx) } else { None };

        if update_daily {
            // once a day, 20 s after start-up (a single sleeping thread, then gone)
            let (tx2, store2) = (tx.clone(), store.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                store2.lock().last_update_check_ticks = util::now_unix();
                store2.save();
                let _ = tx2.send(Cmd::CheckUpdate(false));
            });
        }
        crate::updater::cleanup_old();

        let s = store.lock().clone();
        // after an update: show what changed (never on the very first run)
        let current = crate::updater::current_version();
        let mut whats_new = None;
        if s.welcome_done && s.last_seen_version != current {
            let list = whatsnew::since(&s.last_seen_version);
            if list.is_empty() {
                store.lock().last_seen_version = current.to_string();
                store.save();
            } else {
                whats_new = Some(list);
            }
        }
        let mut app = MuseekApp {
            client_id_input: s.spotify_client_id.clone(),
            store,
            shared,
            tx,
            tab: if s.music_source == "local" { Tab::Player } else { Tab::Queue },
            art_tex: None,
            art_rev: u64::MAX,
            glow: [0x8B, 0x5C, 0xF6],
            resize: None,
            queue_input: String::new(),
            chat_input: String::new(),
            hex_input: String::new(),
            gemini_input: String::new(),
            filter_input: if s.media_app_filter == "auto" { String::new() } else { s.media_app_filter.clone() },
            open: HashMap::new(),
            look_undo: None,
            viz: vec![0.05; 32],
            viz_seed: 12345,
            tour: None,
            welcome: None,
            palette: None,
            lyrics_auto: true,
            lyric_idx: None,
            lyrics_requested_for: String::new(),
            last_wheel: Instant::now(),
            frames: 0,
            zoom_applied: zoom,
            topmost_applied: None,
            efficiency_applied: None,
            typing: false,
            chat_len_seen: 0,
            vol_drag: None,
            pending_size: None,
            lock_applied: None,
            fg_seen: 0,
            native_confirm: false,
            whats_new,
            hide_applied: None,
            player_view: 0,
            player_filter: String::new(),
            discover_input: String::new(),
            sp_search_input: String::new(),
            sp_lib_requested: false,
            sp_in_playlist: false,
            _hotkeys: hotkeys,
            _tray: tray,
        };
        if show_welcome {
            app.welcome = Some(welcome::Welcome::new(first_run, &s));
        }
        app.open.insert("look", true);
        app
    }

    /// Write the working copy of the settings back (immediately visible to the music thread) and queue a disk save.
    pub fn commit(&self, s: &Settings) {
        *self.store.lock() = s.clone();
        self.store.save();
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn snapshot(&self) -> Snap {
        let sh = lock(&self.shared);
        Snap {
            track: sh.track.clone(),
            polled_at: sh.polled_at,
            queue: sh.queue.clone(),
            caps: sh.caps,
            status: sh.status.clone(),
            connected: sh.connected,
            liked: sh.liked,
            lyrics: sh.lyrics.clone(),
            chat: sh.chat.clone(),
            toast: sh.toast.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(4)).map(|(m, _)| m.clone()),
            art_rev: sh.art_rev,
            user_name: sh.user_name.clone(),
            signin_busy: sh.signin_busy,
            signin_msg: sh.signin_msg.clone(),
            update: sh.update.clone(),
            update_msg: sh.update_msg.clone(),
            eq_msg: sh.eq_msg.clone(),
            library: sh.library.clone(),
            favorites: sh.favorites.clone(),
            discover: sh.discover.clone(),
            discover_msg: sh.discover_msg.clone(),
            library_msg: sh.library_msg.clone(),
            sp_results: sh.sp_results.clone(),
            sp_liked: sh.sp_liked.clone(),
            sp_open: sh.sp_open.clone(),
            sp_playlists: sh.sp_playlists.clone(),
            sp_open_name: sh.sp_open_name.clone(),
            sp_msg: sh.sp_msg.clone(),
            sp_player: sh.sp_player.clone(),
            sp_engine: sh.sp_engine.clone(),
        }
    }

    pub fn toast(&self, text: impl Into<String>) {
        lock(&self.shared).toast(text);
    }

    /// Actions that need the UI thread (the rest are handled directly by the hotkey / tray thread).
    fn do_action(&mut self, s: &mut Settings, name: &str) {
        match name {
            "toggle_chatbot" => self.tab = if self.tab == Tab::Chat { Tab::Queue } else { Tab::Chat },
            "toggle_lyrics" => self.tab = if self.tab == Tab::Lyrics { Tab::Queue } else { Tab::Lyrics },
            "customize" => {
                s.compact_mode = false;
                s.show_tabs = true;
                self.tab = Tab::Customize;
            }
            "mini_view" => s.compact_mode = true,
            "full_view" => {
                s.compact_mode = false;
                s.show_tabs = true;
            }
            "command_palette" => {
                self.palette = if self.palette.is_some() { None } else { Some(palette::Palette::new()) };
            }
            _ => {}
        }
        if matches!(name, "toggle_chatbot" | "toggle_lyrics") {
            s.compact_mode = false;
            s.show_tabs = true;
        }
    }
}

impl eframe::App for MuseekApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // fully transparent: the rounded panel is painted by us
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frames += 1;
        if self.frames == 3 {
            sys::apply_overlay_styles();
            sys::install_foreground_hook();
        }

        let orig = self.store.lock().clone();
        let mut s = orig.clone();

        // UI-thread actions from hotkeys / tray
        let actions = std::mem::take(&mut lock(&self.shared).actions);
        for a in actions {
            self.do_action(&mut s, &a);
        }
        if lock(&self.shared).quit {
            self.store.write_now();
            std::process::exit(0);
        }

        // settings that need a native call (only when they change)
        if self.topmost_applied != Some(s.always_on_top) {
            sys::set_topmost(s.always_on_top);
            self.topmost_applied = Some(s.always_on_top);
        }
        if self.efficiency_applied != Some(s.efficiency_mode) {
            sys::efficiency_mode(s.efficiency_mode);
            self.efficiency_applied = Some(s.efficiency_mode);
        }
        // focus moved to another app (a game…): drop anything half-done and re-apply the window state, then redraw
        let epoch = sys::fg_epoch();
        if epoch != self.fg_seen {
            self.fg_seen = epoch;
            self.resize = None;
            self.vol_drag = None;
            self.typing = false;
            self.lock_applied = None;
            sys::allow_focus(false);
            ctx.request_repaint();
        }
        if self.hide_applied != Some(s.hide_in_fullscreen) {
            sys::set_hide_in_fullscreen(s.hide_in_fullscreen);
            self.hide_applied = Some(s.hide_in_fullscreen);
        }
        // Windows minimised us (a game, Win+D…): bring the overlay back
        if ctx.input(|i| i.viewport().minimized) == Some(true) && !sys::is_hidden() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            util::log("overlay was minimised - restoring it");
        }
        // click-through: always follows the single lock flag, whoever changed it (button, hotkey, tray, palette)
        let locked = sys::is_locked();
        if self.lock_applied != Some(locked) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(locked));
            self.lock_applied = Some(locked);
        }
        let zoom = s.ui_scale.clamp(0.7, 1.6);
        if (zoom - self.zoom_applied).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
            self.zoom_applied = zoom;
        }
        // after a zoom change, put the window back to the same size in points (it keeps the same layout, just bigger/smaller)
        if let Some((size, frames)) = self.pending_size {
            if frames == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                self.pending_size = None;
            } else {
                self.pending_size = Some((size, frames - 1));
                ctx.request_repaint();
            }
        }

        let theme = Theme::from(&s);
        ctx.style_mut(|st| {
            st.visuals.override_text_color = Some(theme.fg);
            st.visuals.extreme_bg_color = theme.card;
            st.visuals.selection.bg_fill = theme.accent_soft;
            st.visuals.widgets.noninteractive.fg_stroke.color = theme.fg;
            st.visuals.widgets.inactive.fg_stroke.color = theme.fg;
            st.visuals.widgets.hovered.fg_stroke.color = theme.fg;
            st.visuals.widgets.active.fg_stroke.color = theme.fg;
            st.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, theme.card_border);
            st.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, theme.accent);
            let r = egui::Rounding::same(theme.control_radius.min(14.0));
            st.visuals.widgets.inactive.rounding = r;
            st.visuals.widgets.hovered.rounding = r;
            st.visuals.widgets.active.rounding = r;
            st.visuals.widgets.noninteractive.rounding = r;
        });

        // music files / folders dropped onto the overlay go into the built-in library
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.send(Cmd::LocalAddPaths(dropped));
            self.toast(if s.music_source == "local" { "Adding to your library…" } else { "Adding to your library — switch to the Built-in player to play it" });
        }

        let snap = self.snapshot();
        {
            let mut sh = lock(&self.shared);
            sh.visible = !sys::is_hidden();
            sh.want_queue = self.tab == Tab::Queue && !s.compact_mode && s.show_tabs;
            sh.want_lyrics = self.tab == Tab::Lyrics && !s.compact_mode && s.show_tabs && s.lyrics_enabled;
        }
        if snap.art_rev != self.art_rev {
            self.art_rev = snap.art_rev;
            let art = lock(&self.shared).art.as_ref().map(|a| ((*a.image).clone(), a.glow));
            match art {
                Some((img, glow)) => {
                    self.art_tex = Some(ctx.load_texture("art", img, egui::TextureOptions::LINEAR));
                    self.glow = glow;
                }
                None => self.art_tex = None,
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            self.draw_main(ctx, ui, &mut s, &theme, &snap);
        });

        // short-lived windows
        self.show_welcome(ctx, &mut s, &snap);
        self.show_palette(ctx, &mut s, &snap);
        self.show_whats_new(ctx, &mut s);

        if s != orig {
            self.commit(&s);
        }
        self.schedule_repaint(ctx, &s, &snap);
    }
}

impl MuseekApp {
    /// Repaint only when something is actually changing (progress bar, visualizer, toast…). Otherwise sleep.
    fn schedule_repaint(&self, ctx: &egui::Context, s: &Settings, snap: &Snap) {
        if sys::is_hidden() {
            return;
        }
        let playing = snap.track.as_ref().map_or(false, |t| t.playing);
        if self.tab == Tab::Visuals && playing && !s.reduce_motion && !s.compact_mode {
            ctx.request_repaint_after(Duration::from_millis(66));
        } else if playing && !s.compact_mode || (playing && s.show_progress) {
            let ms = snap.track.as_ref().map_or(1000, |t| (t.duration_ms as f32 / 400.0).clamp(500.0, 1000.0) as u64);
            ctx.request_repaint_after(Duration::from_millis(ms));
        }
        if snap.toast.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

// =============================================================================== setup ====
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let load = |file: &str| std::fs::read(format!(r"C:\Windows\Fonts\{file}")).ok();

    if let Some(bytes) = load("segoeui.ttf") {
        fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(bytes));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "segoe".into());
    }
    let proportional = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let mut bold_chain = proportional.clone();
    if let Some(bytes) = load("segoeuib.ttf") {
        fonts.font_data.insert("segoe-bold".into(), egui::FontData::from_owned(bytes));
        bold_chain.insert(0, "segoe-bold".into());
    }
    fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_chain); // always registered (egui panics on unknown families)
    if let Some(bytes) = load("seguisym.ttf") {
        fonts.font_data.insert("segoe-sym".into(), egui::FontData::from_owned(bytes));
        for fam in [egui::FontFamily::Proportional, egui::FontFamily::Name("bold".into())] {
            fonts.families.entry(fam).or_default().push("segoe-sym".into());
        }
    }
    ctx.set_fonts(fonts);
}

fn key_code(k: &str) -> Option<Code> {
    use Code::*;
    Some(match k {
        "space" => Space,
        "left" => ArrowLeft,
        "right" => ArrowRight,
        "up" => ArrowUp,
        "down" => ArrowDown,
        "enter" | "return" => Enter,
        "esc" | "escape" => Escape,
        "tab" => Tab,
        "a" => KeyA, "b" => KeyB, "c" => KeyC, "d" => KeyD, "e" => KeyE, "f" => KeyF, "g" => KeyG, "h" => KeyH, "i" => KeyI,
        "j" => KeyJ, "k" => KeyK, "l" => KeyL, "m" => KeyM, "n" => KeyN, "o" => KeyO, "p" => KeyP, "q" => KeyQ, "r" => KeyR,
        "s" => KeyS, "t" => KeyT, "u" => KeyU, "v" => KeyV, "w" => KeyW, "x" => KeyX, "y" => KeyY, "z" => KeyZ,
        "0" => Digit0, "1" => Digit1, "2" => Digit2, "3" => Digit3, "4" => Digit4,
        "5" => Digit5, "6" => Digit6, "7" => Digit7, "8" => Digit8, "9" => Digit9,
        "f1" => F1, "f2" => F2, "f3" => F3, "f4" => F4, "f5" => F5, "f6" => F6,
        "f7" => F7, "f8" => F8, "f9" => F9, "f10" => F10, "f11" => F11, "f12" => F12,
        _ => return None,
    })
}

fn parse_hotkey(s: &str) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    let mut code = None;
    for part in s.split('+').map(|p| p.trim().to_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "win" | "windows" | "super" => mods |= Modifiers::SUPER,
            k => code = key_code(k),
        }
    }
    Some(HotKey::new(Some(mods), code?))
}

/// Things that don't need the UI (playback, show/hide, lock, quit) are done right here on the event thread, so they work
/// even while the overlay is hidden. The rest is queued for the UI thread.
fn dispatch(name: &str, store: &Arc<Store>, shared: &SharedRef, tx: &Sender<Cmd>, ctx: &egui::Context) {
    let step = store.lock().volume_step as i32;
    // Hotkeys that change Museek's own window are ignored while a full-screen game is in front, so a stray key combination
    // in a game can't lock or hide the overlay. Play / pause / next / volume still work.
    let window_action = matches!(name, "toggle_overlay" | "toggle_lock" | "toggle_chatbot" | "toggle_lyrics" | "command_palette");
    if window_action {
        if sys::fullscreen_in_front() && store.lock().ignore_ui_hotkeys_in_games {
            util::log(format!("ignored hotkey \"{name}\" (a full-screen app is in front)"));
            return;
        }
        util::log(format!("hotkey / tray action: {name}"));
    }
    match name {
        "voice" => {
            if store.lock().voice_enabled {
                crate::voice::listen_once(tx.clone(), shared.clone(), ctx.clone(), store.clone());
            }
        }
        "play_pause" => { let _ = tx.send(Cmd::PlayPause); }
        "next_track" => { let _ = tx.send(Cmd::Next); }
        "previous_track" => { let _ = tx.send(Cmd::Prev); }
        "volume_up" => { let _ = tx.send(Cmd::VolumeStep(step)); }
        "volume_down" => { let _ = tx.send(Cmd::VolumeStep(-step)); }
        "like_track" => { let _ = tx.send(Cmd::ToggleLike); }
        "toggle_overlay" => {
            let show = sys::is_hidden();
            sys::set_visible(show);
            lock(shared).visible = show;
        }
        "show" => sys::set_visible(true),
        "hide" => sys::set_visible(false),
        "toggle_lock" => sys::set_locked(!sys::is_locked(), "hotkey or tray menu"),
        "quit" => {
            store.write_now();
            std::process::exit(0);
        }
        other => {
            if sys::is_hidden() {
                sys::set_visible(true);
            }
            lock(shared).actions.push(other.to_string());
        }
    }
    ctx.request_repaint();
}

fn setup_hotkeys(store: &Arc<Store>, shared: &SharedRef, tx: &Sender<Cmd>, ctx: &egui::Context) -> Option<GlobalHotKeyManager> {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => m,
        Err(e) => {
            util::log(format!("hotkeys unavailable: {e}"));
            return None;
        }
    };
    let mut map: HashMap<u32, String> = HashMap::new();
    for (name, combo) in store.lock().hotkeys.iter() {
        let Some(hk) = parse_hotkey(combo) else { continue };
        match manager.register(hk) {
            Ok(()) => {
                map.insert(hk.id(), name.clone());
            }
            Err(e) => util::log(format!("could not register {combo}: {e}")),
        }
    }
    // the keyboard's own play / pause / next / previous keys
    if store.lock().media_keys {
        for (code, name) in [(Code::MediaPlayPause, "play_pause"), (Code::MediaTrackNext, "next_track"), (Code::MediaTrackPrevious, "previous_track")] {
            let hk = HotKey::new(None, code);
            match manager.register(hk) {
                Ok(()) => {
                    map.insert(hk.id(), name.to_string());
                }
                Err(e) => util::log(format!("could not register the media key for {name}: {e}")),
            }
        }
    }
    let (store, shared, tx, ctx) = (store.clone(), shared.clone(), tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let rx = GlobalHotKeyEvent::receiver();
        while let Ok(ev) = rx.recv() {
            if ev.state == HotKeyState::Pressed {
                if let Some(name) = map.get(&ev.id) {
                    dispatch(name, &store, &shared, &tx, &ctx);
                }
            }
        }
    });
    Some(manager)
}

pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    let r = c - 1.0;
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (x as f32 + 0.5 - c, y as f32 + 0.5 - c);
            let d = (dx * dx + dy * dy).sqrt();
            if d > r + 0.5 {
                continue;
            }
            let t = (x + y) as f32 / (2.0 * size as f32);
            let (mut rr, mut gg, mut bb) = (0x8B as f32 + (0xEC - 0x8B) as f32 * t, 0x5C as f32 + (0x48 - 0x5C) as f32 * t, 0xF6 as f32 + (0x99 - 0xF6) as f32 * t);
            let (nx, ny) = (dx / size as f32, dy / size as f32);
            let head = ((nx + 0.12).powi(2) + (ny - 0.2).powi(2)).sqrt() < 0.11;
            let stem = nx > -0.03 && nx < 0.04 && ny > -0.28 && ny < 0.2;
            let flag = nx >= 0.04 && nx < 0.26 && ny > -0.28 && ny < -0.18 + (nx - 0.04) * 0.5;
            if head || stem || flag {
                (rr, gg, bb) = (255.0, 255.0, 255.0);
            }
            let a = if d > r - 0.5 { ((r + 0.5 - d) * 255.0).clamp(0.0, 255.0) } else { 255.0 };
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = rr as u8;
            rgba[i + 1] = gg as u8;
            rgba[i + 2] = bb as u8;
            rgba[i + 3] = a as u8;
        }
    }
    rgba
}

fn setup_tray(store: &Arc<Store>, shared: &SharedRef, tx: &Sender<Cmd>, ctx: &egui::Context) -> Option<TrayIcon> {
    let menu = Menu::new();
    let items: Vec<(MenuItem, &'static str)> = vec![
        (MenuItem::new("Show overlay", true, None), "show"),
        (MenuItem::new("Hide overlay", true, None), "hide"),
        (MenuItem::new("Lock / unlock position", true, None), "toggle_lock"),
        (MenuItem::new("Customize…", true, None), "customize"),
    ];
    for (item, _) in &items {
        menu.append(item).ok()?;
    }
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    let quit = MenuItem::new("Quit Museek", true, None);
    menu.append(&quit).ok()?;

    let icon = tray_icon::Icon::from_rgba(app_icon_rgba(32), 32, 32).ok()?;
    let tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("Museek").with_icon(icon).build().ok()?;

    let mut ids: Vec<(tray_icon::menu::MenuId, &'static str)> = items.iter().map(|(i, n)| (i.id().clone(), *n)).collect();
    ids.push((quit.id().clone(), "quit"));
    let (store, shared, tx, ctx) = (store.clone(), shared.clone(), tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let rx = MenuEvent::receiver();
        while let Ok(ev) = rx.recv() {
            if let Some((_, name)) = ids.iter().find(|(id, _)| *id == ev.id) {
                dispatch(name, &store, &shared, &tx, &ctx);
            }
        }
    });
    Some(tray)
}

pub fn vec2_from(w: f32, h: f32) -> Vec2 {
    Vec2::new(w, h)
}
