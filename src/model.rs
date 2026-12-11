//! State shared between the music thread ("hub") and the UI thread.
use crate::updater::UpdateInfo;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub progress_ms: u64, // measured at `Shared::polled_at`
    pub playing: bool,
    pub art_url: Option<String>,
    pub shuffle: bool,
    pub repeat: String, // off | context | track
    pub volume: Option<u32>,
}

/// A song in the built-in player: a file on disk (`path`) or an online track (`stream_id`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LocalTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub path: Option<String>,
    pub stream_id: Option<String>,
    pub art_url: Option<String>,
}

/// A Spotify playlist in the user's library.
#[derive(Clone, Debug, Default)]
pub struct SpPlaylist {
    pub id: String,
    pub name: String,
    pub uri: String,
    pub total: u64,
    pub owner: String,
}

#[derive(Clone, Debug, Default)]
pub struct QueueItem {
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
}

/// What the current source can do (the UI hides what it can't).
#[derive(Clone, Copy, Debug, Default)]
pub struct Caps {
    pub queue: bool,
    pub like: bool,
    pub search: bool,
    pub volume: bool,
    pub volume_keys: bool,
    pub shuffle_repeat: bool,
    pub seek: bool,
}

#[derive(Clone)]
pub enum Lyrics {
    Idle,
    Loading,
    NotFound,
    Lines(Arc<Vec<(f64, String)>>),
}

pub struct ArtImage {
    pub image: Arc<egui::ColorImage>,
    pub glow: [u8; 3],
}

pub struct Shared {
    pub track: Option<Track>,
    pub polled_at: Instant,
    pub queue: Vec<QueueItem>,
    pub caps: Caps,
    pub status: String,
    pub connected: bool,
    pub user_name: Option<String>,
    pub art: Option<ArtImage>,
    pub art_rev: u64,
    pub liked: bool,
    pub lyrics_for: String,
    pub lyrics: Lyrics,
    pub chat: Vec<String>,
    pub toast: Option<(String, Instant)>,
    pub signin_busy: bool,
    pub signin_msg: String,
    pub update: Option<UpdateInfo>,
    pub update_msg: String,
    pub eq_msg: String,
    // built-in player lists
    pub library: Arc<Vec<LocalTrack>>,
    pub favorites: Arc<Vec<LocalTrack>>,
    pub discover: Arc<Vec<LocalTrack>>,
    pub discover_msg: String,
    pub library_msg: String,
    // Spotify browsing + in-app player status
    pub sp_results: Arc<Vec<LocalTrack>>,
    pub sp_liked: Arc<Vec<LocalTrack>>,
    pub sp_open: Arc<Vec<LocalTrack>>,
    pub sp_playlists: Arc<Vec<SpPlaylist>>,
    pub sp_open_name: String,
    pub sp_open_uri: String,
    pub sp_msg: String,
    pub sp_engine: String, // built-in | browser
    pub sp_player: String, // off | reauth | idle | starting | ready | lost | error:<message>
    // hints from the UI to the music thread
    pub want_queue: bool,
    pub want_lyrics: bool,
    pub visible: bool,
    // events for the UI thread (hotkeys, tray menu)
    pub actions: Vec<String>,
    pub quit: bool,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            track: None,
            polled_at: Instant::now(),
            queue: Vec::new(),
            caps: Caps::default(),
            status: "Starting…".into(),
            connected: false,
            user_name: None,
            art: None,
            art_rev: 0,
            liked: false,
            lyrics_for: String::new(),
            lyrics: Lyrics::Idle,
            chat: Vec::new(),
            toast: None,
            signin_busy: false,
            signin_msg: String::new(),
            update: None,
            update_msg: String::new(),
            eq_msg: String::new(),
            library: Arc::new(Vec::new()),
            favorites: Arc::new(Vec::new()),
            discover: Arc::new(Vec::new()),
            discover_msg: String::new(),
            library_msg: String::new(),
            sp_results: Arc::new(Vec::new()),
            sp_liked: Arc::new(Vec::new()),
            sp_open: Arc::new(Vec::new()),
            sp_playlists: Arc::new(Vec::new()),
            sp_open_name: String::new(),
            sp_open_uri: String::new(),
            sp_msg: String::new(),
            sp_engine: "browser".into(),
            sp_player: "off".into(),
            want_queue: false,
            want_lyrics: false,
            visible: true,
            actions: Vec::new(),
            quit: false,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }
}

pub type SharedRef = Arc<Mutex<Shared>>;

pub fn lock(s: &SharedRef) -> MutexGuard<'_, Shared> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}
