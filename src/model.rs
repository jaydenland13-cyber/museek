//! State shared between the music thread ("hub") and the UI thread.
use crate::updater::UpdateInfo;
use eframe::egui;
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
