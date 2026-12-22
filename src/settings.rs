//! settings.json — the same file format as the C# version (PascalCase keys), so both apps can read it.
//! Unknown keys are preserved on save. Writes are debounced: many quick changes = one disk write.
use crate::{sys, util};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    // credentials & sources
    pub music_source: String, // "spotify" | "windows"  (the C# build also has "local" / "web": the Rust player comes later)
    pub media_app_filter: String,
    pub spotify_client_id: String,
    pub gemini_api_key_protected: String,
    pub chatbot_model: String,
    // behaviour
    pub poll_interval_ms: u32,
    pub compact_mode: bool,
    pub auto_hide_when_idle: bool,
    pub notify_on_track_change: bool,
    pub volume_step: u32,
    pub chatbot_enabled: bool,
    pub lyrics_enabled: bool,
    pub update_check_enabled: bool,
    pub update_check_url: String,
    pub efficiency_mode: bool,
    pub always_on_top: bool,
    pub wheel_volume: bool,
    pub spotify_in_app: bool,
    pub spotify_embedded: bool,
    pub spotify_engine: String,
    pub native_consent: bool,
    pub hide_in_fullscreen: bool,
    pub media_keys: bool,
    pub discord_enabled: bool,
    pub discord_hide_paused: bool,
    pub discord_app_id: String,
    pub ignore_ui_hotkeys_in_games: bool,
    pub voice_enabled: bool,
    pub show_visuals_tab: bool,
    // window
    pub overlay_width: i32,
    pub overlay_height: i32,
    pub overlay_x: i32,
    pub overlay_y: i32,
    // look
    pub look: String,
    pub theme_mode: String,
    pub accent_color: String,
    pub bg_color_override: Option<String>,
    pub text_color_override: Option<String>,
    pub overlay_opacity: f32,
    pub corner_radius: i32,
    pub card_radius: i32,
    pub control_radius: i32,
    pub border_width: i32,
    pub border_accent: bool,
    pub progress_bar_height: i32,
    pub progress_round: bool,
    pub play_style: String,
    pub dot_style: String,
    pub density: String,
    pub ambient_glow: bool,
    pub ui_scale: f32,
    // layout toggles
    pub show_art: bool,
    pub show_album: bool,
    pub show_progress: bool,
    pub show_controls: bool,
    pub show_footer: bool,
    pub show_tabs: bool,
    pub show_now_playing_label: bool,
    pub show_artist_name: bool,
    pub show_time_text: bool,
    pub show_shuffle_button: bool,
    pub show_repeat_button: bool,
    pub show_like_button: bool,
    // accessibility
    pub high_contrast: bool,
    pub reduce_motion: bool,
    // misc
    pub eq_preset: String,
    pub welcome_done: bool,
    pub show_sign_in_on_start: bool,
    pub tour_done: bool,
    pub last_seen_version: String,
    pub last_update_check_ticks: i64,
    pub settings_version: i32,
    pub hotkeys: HashMap<String, String>,
    /// Keys this version doesn't know (written by the C# build) — kept so nothing is lost.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

pub fn default_hotkeys() -> HashMap<String, String> {
    [
        ("play_pause", "ctrl+alt+space"),
        ("next_track", "ctrl+alt+right"),
        ("previous_track", "ctrl+alt+left"),
        ("toggle_overlay", "ctrl+alt+m"),
        ("toggle_chatbot", "ctrl+alt+c"),
        ("toggle_lock", "ctrl+alt+l"),
        ("volume_up", "ctrl+alt+up"),
        ("volume_down", "ctrl+alt+down"),
        ("like_track", "ctrl+alt+u"),
        ("toggle_lyrics", "ctrl+alt+y"),
        ("command_palette", "ctrl+alt+p"),
        ("voice", "ctrl+alt+v"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            music_source: String::new(),
            media_app_filter: "auto".into(),
            spotify_client_id: String::new(),
            gemini_api_key_protected: String::new(),
            chatbot_model: "gemini-3.6-flash".into(),
            poll_interval_ms: 5000,
            compact_mode: false,
            auto_hide_when_idle: false,
            notify_on_track_change: false,
            volume_step: 10,
            chatbot_enabled: true,
            lyrics_enabled: true,
            update_check_enabled: true,
            update_check_url: String::new(),
            efficiency_mode: true,
            always_on_top: true,
            wheel_volume: true,
            spotify_in_app: true,
            spotify_embedded: true,
            spotify_engine: String::new(),
            native_consent: false,
            hide_in_fullscreen: false,
            media_keys: true,
            discord_enabled: false,
            discord_hide_paused: true,
            discord_app_id: String::new(),
            ignore_ui_hotkeys_in_games: true,
            voice_enabled: true,
            show_visuals_tab: false,
            overlay_width: 432,
            overlay_height: 690,
            overlay_x: 40,
            overlay_y: 40,
            look: "aurora".into(),
            theme_mode: "dark".into(),
            accent_color: "#8B5CF6".into(),
            bg_color_override: Some("#0F172A".into()),
            text_color_override: None,
            overlay_opacity: 0.88,
            corner_radius: 24,
            card_radius: 12,
            control_radius: 12,
            border_width: 1,
            border_accent: false,
            progress_bar_height: 8,
            progress_round: true,
            play_style: "gradient".into(),
            dot_style: "color".into(),
            density: "comfortable".into(),
            ambient_glow: true,
            ui_scale: 1.0,
            show_art: true,
            show_album: false,
            show_progress: true,
            show_controls: true,
            show_footer: true,
            show_tabs: true,
            show_now_playing_label: false,
            show_artist_name: true,
            show_time_text: true,
            show_shuffle_button: true,
            show_repeat_button: true,
            show_like_button: true,
            high_contrast: false,
            reduce_motion: false,
            eq_preset: "flat".into(),
            welcome_done: false,
            show_sign_in_on_start: true,
            tour_done: false,
            last_seen_version: String::new(),
            last_update_check_ticks: 0,
            settings_version: 6,
            hotkeys: default_hotkeys(),
            extra: serde_json::Map::new(),
        }
    }
}

impl Settings {
    /// Gemini key: environment variable, then .env next to the exe, then the encrypted value in settings.json.
    pub fn gemini_key(&self) -> String {
        if let Ok(v) = std::env::var("GEMINI_API_KEY") {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
        if let Ok(text) = std::fs::read_to_string(util::base_dir().join(".env")) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("GEMINI_API_KEY=") {
                    let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !v.is_empty() {
                        return v.to_string();
                    }
                }
            }
        }
        if self.gemini_api_key_protected.is_empty() {
            return String::new();
        }
        sys::unprotect(&self.gemini_api_key_protected).unwrap_or_default()
    }

    pub fn set_gemini_key(&mut self, key: &str) {
        self.gemini_api_key_protected = if key.trim().is_empty() { String::new() } else { sys::protect(key.trim()).unwrap_or_default() };
    }

    /// How Spotify plays: "web" (official, in Museek's hidden engine / a browser tab), "remote" (another device) or
    /// "native" (unofficial, only after the warning was accepted).
    pub fn spotify_engine_kind(&self) -> &'static str {
        match self.spotify_engine.as_str() {
            "native" if self.native_consent && crate::native::AVAILABLE => "native",
            "remote" => "remote",
            "web" => "web",
            _ => {
                if self.spotify_in_app { "web" } else { "remote" }
            }
        }
    }

    pub fn is_light(&self) -> bool {
        self.theme_mode.eq_ignore_ascii_case("light")
    }
}

fn path() -> std::path::PathBuf {
    util::base_dir().join("settings.json")
}

fn load_from_disk() -> Settings {
    let mut s: Settings = std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    for (k, v) in default_hotkeys() {
        s.hotkeys.entry(k).or_insert(v);
    }
    // Settings written by the C# build keep working; existing users skip the first-run flow.
    if s.settings_version < 5 {
        if !s.music_source.is_empty() {
            s.welcome_done = true;
        }
        s.settings_version = 5;
    }
    // v6: a calmer default layout (the song card without the label and the album line, no Visuals tab)
    if s.settings_version < 6 {
        s.show_now_playing_label = false;
        s.show_album = false;
        s.show_visuals_tab = false;
        s.settings_version = 6;
    }
    s.ui_scale = s.ui_scale.clamp(0.7, 1.6);
    s.overlay_width = s.overlay_width.clamp(360, 4000);
    s.overlay_height = s.overlay_height.clamp(470, 4000);
    s
}

/// Shared settings plus the debounced writer.
pub struct Store {
    inner: Mutex<Settings>,
    tx: Sender<()>,
}

impl Store {
    pub fn load() -> Arc<Store> {
        let (tx, rx) = channel::<()>();
        let store = Arc::new(Store { inner: Mutex::new(load_from_disk()), tx });
        let weak = Arc::downgrade(&store);
        std::thread::spawn(move || {
            // no timers: sleeps until a save is requested, then waits for 600 ms of quiet before writing
            while rx.recv().is_ok() {
                loop {
                    match rx.recv_timeout(Duration::from_millis(600)) {
                        Ok(()) => continue,
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                match weak.upgrade() {
                    Some(s) => s.write_now(),
                    None => return,
                }
            }
        });
        store
    }

    pub fn lock(&self) -> MutexGuard<'_, Settings> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queue a save (call after changing something).
    pub fn save(&self) {
        let _ = self.tx.send(());
    }

    pub fn write_now(&self) {
        let json = serde_json::to_string_pretty(&*self.lock());
        match json {
            Ok(j) => {
                if let Err(e) = std::fs::write(path(), j) {
                    util::log(format!("could not save settings: {e}"));
                }
            }
            Err(e) => util::log(format!("could not serialise settings: {e}")),
        }
    }
}
