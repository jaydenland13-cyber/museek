//! The music thread ("hub"): owns Spotify / Windows media, polls the active one, runs commands from the UI, runs long jobs
//! (sign-in, chat, updates) on helper threads, and publishes everything to `Shared`. The UI is only woken up when something
//! actually changed, so an idle overlay costs ~nothing.
use crate::model::*;
use crate::settings::Store;
use crate::spotify::{self, Spotify};
use crate::winmedia::WinMedia;
use crate::native::{self, NCmd, NativeEvent};
use crate::{art, audio, audius, chat, discord, embedded, eq, local, lyrics, spplayer, sys, updater, util};
use std::collections::HashSet;
use eframe::egui;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    Seek(u64),
    SetVolume(u32),
    VolumeStep(i32),
    ToggleShuffle,
    CycleRepeat,
    ToggleLike,
    AddToQueue(String),
    SearchPlay(String),
    SourceChanged,
    SignIn,
    CancelSignIn,
    SignOut,
    SignInDone(Result<spotify::Token, String>),
    Refresh,
    NeedLyrics,
    Chat(String),
    PlaySuggestions(Vec<(String, String)>),
    ApplyEq(String),
    CheckUpdate(bool),
    InstallUpdate,
    // built-in player
    LocalAddFolder,
    LocalAddFiles,
    LocalAddPaths(Vec<std::path::PathBuf>),
    LocalScanDone(Vec<LocalTrack>),
    LocalRemove(String),
    LocalPlay { list: u8, id: String }, // list: 0 = my music, 1 = favourites, 2 = discover
    LocalPlayAll(bool),
    LocalPlayList(Vec<LocalTrack>),
    LocalSearch(String),
    LocalTrending,
    LocalDiscover(Vec<LocalTrack>, String),
    LocalFavorite(LocalTrack),
    LocalEnded(u64),
    LocalFailed(u64, String),
    LocalBytes(u64, Arc<Vec<u8>>),
    // Spotify browsing and in-app playback
    SpStartPlayer,
    SpSearch(String),
    SpLoadLibrary,
    SpOpenPlaylist { id: String, name: String, uri: String },
    SpPlay { list: u8, id: String }, // list: 0 = search results, 1 = liked songs, 2 = the open playlist
    SpPlayPlaylist(String),
    SpSaved { id: String, saved: bool },
    // native Spotify engine (optional, unofficial)
    NativeEvent(NativeEvent),
    NativeRetry,
}

/// A "start playing this" request that may have to wait until the in-app player tab is ready.
struct SpPlay {
    uris: Vec<String>,
    context: Option<String>,
    offset: Option<String>,
}

enum ArtSource {
    Bytes(Vec<u8>),
    Url(String),
}

const SPOTIFY_CAPS: Caps = Caps { queue: true, like: true, search: true, volume: true, volume_keys: false, shuffle_repeat: true, seek: true };
const WINDOWS_CAPS: Caps = Caps { queue: false, like: false, search: false, volume: false, volume_keys: true, shuffle_repeat: true, seek: true };

struct Hub {
    store: Arc<Store>,
    shared: SharedRef,
    ctx: egui::Context,
    tx: Sender<Cmd>,
    agent: ureq::Agent,
    spotify: Spotify,
    win: WinMedia,
    last_track_id: String,
    last_queue: Instant,
    queue_for: String,
    next_poll: Instant,
    signin_cancel: Option<Arc<AtomicBool>>,
    // built-in player
    audio_tx: Sender<audio::AudioCmd>,
    audio: Arc<audio::AudioState>,
    library: Vec<LocalTrack>,
    favorites: Vec<LocalTrack>,
    discover: Vec<LocalTrack>,
    queue: local::PlayQueue,
    current: Option<LocalTrack>,
    art_pending: Option<Vec<u8>>,
    volume: f32,
    gen: u64,
    loading: bool,
    finished: bool,
    fail_streak: u8,
    dl_agent: ureq::Agent,
    // Spotify in-app player
    sp_host: Option<spplayer::SpHost>,
    sp_pending: Option<SpPlay>,
    sp_opened: Option<Instant>,
    sp_embedded: Option<embedded::EmbeddedPlayer>,
    sp_embedded_failed: bool,
    // native Spotify engine
    native: Option<native::Native>,
    nat_ready: bool,
    nat_logging_in: bool,
    nat_playing: bool,
    nat_pos_ms: u64,
    nat_pos_at: Instant,
    nat_loaded_at: Instant,
    nat_pending: Option<(u64, String)>,
    nat_error: Option<String>,
    // Discord status + idle handling of the Spotify engine
    discord: Option<discord::Discord>,
    discord_app: String,
    discord_last: Option<discord::Presence>,
    sp_idle_since: Option<Instant>,
    sp_idle_closed: bool,
}

pub fn spawn(store: Arc<Store>, shared: SharedRef, ctx: egui::Context) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let tx2 = tx.clone();
    let _ = std::thread::Builder::new().name("museek-hub".into()).spawn(move || {
        sys::ro_init();
        let (audio_tx, audio_state) = audio::spawn(tx2.clone());
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(12)).user_agent("Museek/1.2").build();
        let mut hub = Hub {
            store,
            shared,
            ctx,
            tx: tx2,
            spotify: Spotify::new(agent.clone()),
            agent,
            win: WinMedia::new(),
            last_track_id: String::new(),
            last_queue: Instant::now(),
            queue_for: String::new(),
            next_poll: Instant::now(),
            signin_cancel: None,
            audio_tx,
            audio: audio_state,
            library: local::load_library(),
            favorites: local::load_favorites(),
            discover: Vec::new(),
            queue: local::PlayQueue::new(),
            current: None,
            art_pending: None,
            volume: 0.6,
            gen: 0,
            loading: false,
            finished: false,
            fail_streak: 0,
            sp_host: None,
            sp_pending: None,
            sp_opened: None,
            sp_embedded: None,
            sp_embedded_failed: false,
            native: None,
            nat_ready: false,
            nat_logging_in: false,
            nat_playing: false,
            nat_pos_ms: 0,
            nat_pos_at: Instant::now(),
            nat_loaded_at: Instant::now(),
            nat_pending: None,
            nat_error: None,
            discord: None,
            discord_app: String::new(),
            discord_last: None,
            sp_idle_since: None,
            sp_idle_closed: false,
            dl_agent: ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(45)).user_agent("Museek/1.4").build(),
        };
        let _ = hub.audio_tx.send(audio::AudioCmd::Volume(audio::gain_for(hub.volume)));
        hub.local_publish_lists();
        hub.run(rx);
    });
    tx
}

fn fetch_bytes(agent: &ureq::Agent, url: &str) -> Option<Vec<u8>> {
    let resp = agent.get(url).call().ok()?;
    let mut v = Vec::new();
    resp.into_reader().take(8_000_000).read_to_end(&mut v).ok()?;
    Some(v)
}

fn push_chat(shared: &SharedRef, ctx: &egui::Context, line: String) {
    lock(shared).chat.push(line);
    ctx.request_repaint();
}

impl Hub {
    fn run(&mut self, rx: Receiver<Cmd>) {
        self.on_source_changed();
        loop {
            let wait = self.next_poll.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(cmd) => {
                    // one failing action must never take the music thread down with it
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle(cmd)));
                    if outcome.is_err() {
                        util::log("a command failed unexpectedly (see crash_log.txt)");
                        self.toast("Something went wrong with that action.");
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= self.next_poll {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.poll())).is_err() {
                    util::log("a refresh failed unexpectedly (see crash_log.txt)");
                    self.next_poll = Instant::now() + Duration::from_secs(5);
                }
            }
        }
    }

    fn source(&self) -> String {
        let s = self.store.lock();
        match s.music_source.as_str() {
            "windows" => "windows".into(),
            "local" => "local".into(),
            _ => "spotify".into(),
        }
    }

    fn filter(&self) -> String {
        self.store.lock().media_app_filter.clone()
    }

    fn toast(&self, text: impl Into<String>) {
        lock(&self.shared).toast(text);
        self.ctx.request_repaint();
    }

    fn refresh_soon(&mut self) {
        self.next_poll = Instant::now() + Duration::from_millis(350);
    }

    fn report(&mut self, r: anyhow::Result<()>) {
        if let Err(e) = r {
            let m = e.to_string();
            util::log(format!("command failed: {m}"));
            let text = if m.contains("NO_ACTIVE_DEVICE") || m.contains("404") {
                if self.sp_inapp() {
                    "Pick a song in the Player tab to play it inside Museek.".to_string()
                } else {
                    "Start Spotify on a device first (phone, PC or speaker).".to_string()
                }
            } else if m.contains("403") {
                "Spotify says no (Premium needed, or you aren't allowed on this app).".to_string()
            } else {
                m.chars().take(90).collect()
            };
            self.toast(text);
        }
        self.refresh_soon();
    }

    // ------------------------------------------------------------------ source switching ----
    fn on_source_changed(&mut self) {
        {
            let mut sh = lock(&self.shared);
            sh.track = None;
            sh.queue.clear();
            sh.art = None;
            sh.art_rev += 1;
            sh.lyrics = Lyrics::Idle;
            sh.lyrics_for.clear();
            sh.liked = false;
            sh.status = "Connecting…".into();
        }
        self.last_track_id.clear();
        let src = self.source();
        if src != "local" && !self.native_active() {
            let _ = self.audio_tx.send(audio::AudioCmd::Stop);
            if let Some(n) = &self.native {
                n.send(NCmd::Stop);
            }
            self.nat_playing = false;
            self.current = None;
            self.loading = false;
        }
        if src == "windows" {
            self.win.connect();
        } else if src == "spotify" {
            self.spotify.client_id = self.store.lock().spotify_client_id.trim().to_string();
            if !self.spotify.is_signed_in() {
                self.spotify.load_cached();
            }
            if self.spotify.is_signed_in() && self.spotify.user_name.is_none() {
                self.spotify.load_user();
            }
            lock(&self.shared).user_name = self.spotify.user_name.clone();
        }
        self.next_poll = Instant::now();
        self.ctx.request_repaint();
    }

    // ------------------------------------------------------------------------- polling ----
    fn poll(&mut self) {
        let (poll_ms, visible, want_queue) = {
            let s = self.store.lock();
            let sh = lock(&self.shared);
            (s.poll_interval_ms.max(2000) as u64, sh.visible, sh.want_queue)
        };
        let src = self.source();
        let windows = src == "windows";
        if windows {
            self.poll_windows();
        } else if src == "local" || self.native_active() {
            self.poll_local();
        } else {
            self.poll_spotify(visible && want_queue);
        }

        let (playing, remaining) = {
            let sh = lock(&self.shared);
            match &sh.track {
                Some(t) => (t.playing, t.duration_ms.saturating_sub(t.progress_ms)),
                None => (false, 0),
            }
        };
        let want_lyrics = lock(&self.shared).want_lyrics;
        if want_lyrics {
            self.start_lyrics();
        }
        let mut ms = if !visible || !playing { if windows { 6000 } else { 8000 } } else if windows { 3000 } else if src == "local" || self.native_active() { 4000 } else { poll_ms };
        if playing && remaining > 0 && remaining + 400 < ms {
            ms = (remaining + 400).max(500); // wake up when the song ends so the next one shows promptly
        }
        self.next_poll = Instant::now() + Duration::from_millis(ms);
        self.ctx.request_repaint();
        self.discord_tick();
    }

    fn poll_spotify(&mut self, fetch_queue: bool) {
        self.spotify.client_id = self.store.lock().spotify_client_id.trim().to_string();
        if !self.spotify.is_signed_in() {
            let mut sh = lock(&self.shared);
            sh.connected = false;
            sh.track = None;
            sh.caps = SPOTIFY_CAPS;
            sh.status = "Not signed in — open Customize → Account".into();
            return;
        }
        self.sp_tick();
        match self.spotify.current() {
            Ok(track) => {
                self.publish(track, SPOTIFY_CAPS, "Connected to Spotify".into(), None);
                let (id, has_track) = {
                    let sh = lock(&self.shared);
                    (sh.track.as_ref().map(|t| t.id.clone()).unwrap_or_default(), sh.track.is_some())
                };
                if fetch_queue && has_track && (self.queue_for != id || self.last_queue.elapsed() > Duration::from_secs(30)) {
                    if let Ok(q) = self.spotify.queue() {
                        lock(&self.shared).queue = q;
                    }
                    self.queue_for = id;
                    self.last_queue = Instant::now();
                }
            }
            Err(e) => {
                util::log(format!("Spotify poll failed: {e}"));
                let mut sh = lock(&self.shared);
                sh.status = format!("Spotify: {}", e.to_string().chars().take(70).collect::<String>());
            }
        }
    }

    fn poll_windows(&mut self) {
        let filter = self.filter();
        self.win.connect();
        let snap = self.win.current(&filter);
        let status = match &self.win.app_name {
            Some(n) => format!("{n} · via Windows media"),
            None => "Waiting for a media app (open Apple Music and play something)".into(),
        };
        match snap {
            Some(s) => self.publish(Some(s.track), WINDOWS_CAPS, status, s.art),
            None => self.publish(None, WINDOWS_CAPS, status, None),
        }
    }

    fn publish(&mut self, track: Option<Track>, caps: Caps, status: String, art_bytes: Option<Vec<u8>>) {
        let new_id = track.as_ref().map(|t| t.id.clone()).unwrap_or_default();
        let changed = new_id != self.last_track_id;
        {
            let mut sh = lock(&self.shared);
            sh.polled_at = Instant::now();
            sh.caps = caps;
            sh.status = status;
            sh.connected = true;
            sh.track = track.clone();
            if changed {
                sh.lyrics = Lyrics::Idle;
                sh.lyrics_for = new_id.clone();
                sh.liked = false;
                sh.queue.clear();
                if track.is_none() {
                    sh.art = None;
                    sh.art_rev += 1;
                }
            }
        }
        if !changed {
            return;
        }
        self.last_track_id = new_id.clone();
        let Some(t) = track else { return };
        if let Some(bytes) = art_bytes {
            self.spawn_art(new_id.clone(), ArtSource::Bytes(bytes));
        } else if let Some(url) = &t.art_url {
            self.spawn_art(new_id.clone(), ArtSource::Url(url.clone()));
        }
        if caps.like && self.spotify.is_signed_in() {
            let liked = self.spotify.is_saved(&t.id);
            lock(&self.shared).liked = liked;
        }
    }

    fn spawn_art(&self, id: String, src: ArtSource) {
        let agent = self.agent.clone();
        let shared = self.shared.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let bytes = match src {
                ArtSource::Bytes(b) => Some(b),
                ArtSource::Url(u) => fetch_bytes(&agent, &u),
            };
            let Some(img) = bytes.as_deref().and_then(art::decode) else { return };
            let mut sh = lock(&shared);
            if sh.track.as_ref().map_or(false, |t| t.id == id) {
                sh.art = Some(img);
                sh.art_rev += 1;
                drop(sh);
                ctx.request_repaint();
            }
        });
    }

    // ------------------------------------------------------------------------ commands ----
    fn handle(&mut self, cmd: Cmd) {
        let local_src = self.source() == "local" || self.native_active();
        let cmd = match self.handle_local(cmd, local_src) {
            Some(c) => c,
            None => return,
        };
        let windows = self.source() == "windows";
        let filter = self.filter();
        let (track, liked) = {
            let sh = lock(&self.shared);
            (sh.track.clone(), sh.liked)
        };
        match cmd {
            Cmd::PlayPause => {
                if windows {
                    self.win.toggle(&filter);
                    self.refresh_soon();
                } else {
                    let r = if track.as_ref().map_or(false, |t| t.playing) { self.spotify.pause() } else { self.spotify.resume() };
                    self.report(r);
                }
            }
            Cmd::Next => {
                if windows { self.win.next(&filter); self.refresh_soon(); } else { let r = self.spotify.next(); self.report(r); }
            }
            Cmd::Prev => {
                if windows { self.win.previous(&filter); self.refresh_soon(); } else { let r = self.spotify.previous(); self.report(r); }
            }
            Cmd::Seek(ms) => {
                {
                    let mut sh = lock(&self.shared);
                    if let Some(t) = sh.track.as_mut() {
                        t.progress_ms = ms; // optimistic: the bar jumps right away
                    }
                    sh.polled_at = Instant::now();
                }
                if windows { self.win.seek(&filter, ms); self.refresh_soon(); } else { let r = self.spotify.seek(ms); self.report(r); }
            }
            Cmd::SetVolume(p) => {
                if !windows {
                    let r = self.spotify.set_volume(p);
                    if let Some(t) = lock(&self.shared).track.as_mut() { t.volume = Some(p); }
                    self.report(r);
                }
            }
            Cmd::VolumeStep(delta) => {
                if windows {
                    sys::press_volume(delta > 0, (delta.unsigned_abs() / 2).max(1));
                    self.toast(if delta > 0 { "Volume up" } else { "Volume down" });
                } else if let Some(v) = track.as_ref().and_then(|t| t.volume) {
                    let p = (v as i32 + delta).clamp(0, 100) as u32;
                    self.toast(format!("Volume {p}%"));
                    let r = self.spotify.set_volume(p);
                    if let Some(t) = lock(&self.shared).track.as_mut() { t.volume = Some(p); }
                    self.report(r);
                }
            }
            Cmd::ToggleShuffle => {
                let on = track.as_ref().map_or(false, |t| t.shuffle);
                if windows { self.win.set_shuffle(&filter, !on); self.refresh_soon(); } else { let r = self.spotify.set_shuffle(!on); self.report(r); }
            }
            Cmd::CycleRepeat => {
                let cur = track.as_ref().map(|t| t.repeat.clone()).unwrap_or_else(|| "off".into());
                if windows {
                    self.win.cycle_repeat(&filter, &cur);
                    self.refresh_soon();
                } else {
                    let next = match cur.as_str() { "off" => "context", "context" => "track", _ => "off" };
                    let r = self.spotify.set_repeat(next);
                    self.report(r);
                }
            }
            Cmd::ToggleLike => {
                if let (false, Some(t)) = (windows, &track) {
                    match self.spotify.set_saved(&t.id, !liked) {
                        Ok(()) => {
                            lock(&self.shared).liked = !liked;
                            self.toast(if liked { "Removed from your liked songs" } else { "Added to your liked songs" });
                        }
                        Err(e) => self.report(Err(e)),
                    }
                    self.ctx.request_repaint();
                }
            }
            Cmd::AddToQueue(q) => {
                if !windows {
                    match self.spotify.add_to_queue(&q) {
                        Ok(Some(label)) => { self.toast(format!("Added: {label}")); self.last_queue = Instant::now() - Duration::from_secs(60); self.refresh_soon(); }
                        Ok(None) => self.toast("Couldn't find that song."),
                        Err(e) => self.report(Err(e)),
                    }
                }
            }
            Cmd::SearchPlay(q) => {
                if !windows {
                    match self.spotify.search_and_play(&q) {
                        Ok(Some(label)) => { self.toast(format!("Playing {label}")); self.refresh_soon(); }
                        Ok(None) => self.toast(format!("Couldn't find “{q}”")),
                        Err(e) => self.report(Err(e)),
                    }
                }
            }
            Cmd::SourceChanged => self.on_source_changed(),
            Cmd::Refresh => self.next_poll = Instant::now(),
            Cmd::SignIn => self.start_sign_in(),
            Cmd::CancelSignIn => {
                if let Some(c) = &self.signin_cancel { c.store(true, Ordering::Relaxed); }
            }
            Cmd::SignInDone(result) => self.finish_sign_in(result),
            Cmd::SignOut => {
                self.spotify.sign_out();
                {
                    let mut sh = lock(&self.shared);
                    sh.user_name = None;
                    sh.signin_msg.clear();
                }
                self.on_source_changed();
            }
            Cmd::NeedLyrics => self.start_lyrics(),
            Cmd::Chat(text) => self.start_chat(text),
            Cmd::PlaySuggestions(songs) => self.play_suggestions(songs, windows),
            Cmd::ApplyEq(preset) => {
                let (_, msg) = eq::apply(&preset);
                lock(&self.shared).eq_msg = msg;
                self.ctx.request_repaint();
            }
            Cmd::CheckUpdate(manual) => self.start_update_check(manual),
            Cmd::InstallUpdate => self.start_install(),

            // ---- Spotify browsing / in-app playback ----
            Cmd::SpStartPlayer => {
                if let Some(h) = &self.sp_host {
                    h.clear_error();
                }
                self.sp_opened = None;
                self.sp_start_player(true);
            }
            Cmd::SpSearch(q) => {
                let r = self.spotify.search_tracks(&q);
                {
                    let mut sh = lock(&self.shared);
                    match r {
                        Ok(v) => {
                            sh.sp_msg = if v.is_empty() { format!("No results for “{q}”") } else { format!("{} results", v.len()) };
                            sh.sp_results = Arc::new(v);
                        }
                        Err(e) => sh.sp_msg = format!("Search failed: {}", e.to_string().chars().take(90).collect::<String>()),
                    }
                }
                self.ctx.request_repaint();
            }
            Cmd::SpLoadLibrary => {
                let liked = self.spotify.liked_tracks();
                let lists = self.spotify.playlists();
                {
                    let mut sh = lock(&self.shared);
                    sh.sp_msg.clear();
                    match liked {
                        Ok(v) => sh.sp_liked = Arc::new(v),
                        Err(e) => sh.sp_msg = format!("Couldn't load liked songs: {}", e.to_string().chars().take(80).collect::<String>()),
                    }
                    match lists {
                        Ok(v) => sh.sp_playlists = Arc::new(v),
                        Err(e) => sh.sp_msg = format!("Couldn't load playlists: {}", e.to_string().chars().take(80).collect::<String>()),
                    }
                }
                self.ctx.request_repaint();
            }
            Cmd::SpOpenPlaylist { id, name, uri } => {
                let r = self.spotify.playlist_tracks(&id);
                {
                    let mut sh = lock(&self.shared);
                    sh.sp_open_name = name;
                    sh.sp_open_uri = uri;
                    match r {
                        Ok(v) => {
                            sh.sp_msg.clear();
                            sh.sp_open = Arc::new(v);
                        }
                        Err(e) => {
                            sh.sp_open = Arc::new(Vec::new());
                            sh.sp_msg = format!("Couldn't open this playlist ({}). You can still play it.", e.to_string().chars().take(60).collect::<String>());
                        }
                    }
                }
                self.ctx.request_repaint();
            }
            Cmd::SpPlay { list, id } => {
                let (results, liked, open, open_uri) = {
                    let sh = lock(&self.shared);
                    (sh.sp_results.clone(), sh.sp_liked.clone(), sh.sp_open.clone(), sh.sp_open_uri.clone())
                };
                if self.native_active() {
                    let items: Vec<LocalTrack> = match list {
                        0 => (*results).clone(),
                        1 => (*liked).clone(),
                        _ => (*open).clone(),
                    };
                    let shuffle = self.queue.shuffle;
                    self.local_play_list(items, Some(&id), shuffle);
                } else if list == 2 && !open_uri.is_empty() {
                    self.sp_play_request(SpPlay { uris: Vec::new(), context: Some(open_uri), offset: Some(id) });
                } else {
                    let src: &Vec<LocalTrack> = match list {
                        0 => &results,
                        1 => &liked,
                        _ => &open,
                    };
                    let pos = src.iter().position(|t| t.id == id).unwrap_or(0);
                    let uris: Vec<String> = src.iter().skip(pos).take(100).map(|t| t.id.clone()).collect();
                    self.sp_play_request(SpPlay { uris, context: None, offset: None });
                }
            }
            Cmd::SpPlayPlaylist(uri) => {
                if self.native_active() {
                    let id = uri.rsplit(':').next().unwrap_or("").to_string();
                    match self.spotify.playlist_tracks(&id) {
                        Ok(items) => {
                            let shuffle = self.queue.shuffle;
                            self.local_play_list(items, None, shuffle);
                        }
                        Err(e) => self.report(Err(e)),
                    }
                } else {
                    self.sp_play_request(SpPlay { uris: Vec::new(), context: Some(uri), offset: None });
                }
            }
            Cmd::SpSaved { id, saved } => {
                let bare = id.rsplit(':').next().unwrap_or(&id).to_string();
                match self.spotify.set_saved(&bare, saved) {
                    Ok(()) => {
                        let mut sh = lock(&self.shared);
                        let mut liked: Vec<LocalTrack> = (*sh.sp_liked).clone();
                        if saved {
                            let found = sh.sp_results.iter().chain(sh.sp_open.iter()).find(|t| t.id == id).cloned();
                            if let Some(t) = found {
                                if !liked.iter().any(|x| x.id == id) {
                                    liked.insert(0, t);
                                }
                            }
                        } else {
                            liked.retain(|t| t.id != id);
                        }
                        sh.sp_liked = Arc::new(liked);
                        sh.toast(if saved { "Added to your liked songs" } else { "Removed from your liked songs" });
                    }
                    Err(e) => self.report(Err(e)),
                }
                self.ctx.request_repaint();
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------------------- sign-in ----
    fn start_sign_in(&mut self) {
        if self.signin_cancel.is_some() && lock(&self.shared).signin_busy {
            return;
        }
        let client_id = self.store.lock().spotify_client_id.trim().to_string();
        if client_id.is_empty() {
            lock(&self.shared).signin_msg = "Paste your Spotify Client ID first.".into();
            self.ctx.request_repaint();
            return;
        }
        self.spotify.client_id = client_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.signin_cancel = Some(cancel.clone());
        {
            let mut sh = lock(&self.shared);
            sh.signin_busy = true;
            sh.signin_msg = "Opening Spotify in your browser — approve access, then come back here.".into();
        }
        self.ctx.request_repaint();
        let (agent, tx) = (self.agent.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let r = spotify::sign_in(&agent, &client_id, cancel).map_err(|e| e.to_string());
            let _ = tx.send(Cmd::SignInDone(r));
        });
    }

    fn finish_sign_in(&mut self, result: Result<spotify::Token, String>) {
        self.signin_cancel = None;
        match result {
            Ok(token) => {
                self.spotify.set_token(token);
                self.spotify.load_user();
                let name = self.spotify.user_name.clone();
                {
                    let mut sh = lock(&self.shared);
                    sh.signin_busy = false;
                    sh.user_name = name.clone();
                    sh.signin_msg = format!("✓ Signed in as {}", name.unwrap_or_else(|| "your Spotify account".into()));
                }
                self.next_poll = Instant::now();
            }
            Err(e) => {
                let mut sh = lock(&self.shared);
                sh.signin_busy = false;
                sh.signin_msg = format!("Couldn't sign in: {e}");
            }
        }
        self.ctx.request_repaint();
    }

    // ------------------------------------------------------------------- lyrics / chat ----
    fn start_lyrics(&mut self) {
        let (id, title, artist, dur) = {
            let sh = lock(&self.shared);
            match &sh.track {
                Some(t) if matches!(sh.lyrics, Lyrics::Idle) && sh.lyrics_for == t.id => (t.id.clone(), t.title.clone(), t.artist.clone(), t.duration_ms),
                _ => return,
            }
        };
        lock(&self.shared).lyrics = Lyrics::Loading;
        let (agent, shared, ctx) = (self.agent.clone(), self.shared.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = lyrics::fetch_cached(&agent, &title, &artist, dur);
            let mut sh = lock(&shared);
            if sh.track.as_ref().map_or(false, |t| t.id == id) {
                sh.lyrics = match found {
                    Some(lines) => Lyrics::Lines(Arc::new(lines)),
                    None => Lyrics::NotFound,
                };
                drop(sh);
                ctx.request_repaint();
            }
        });
    }

    fn start_chat(&mut self, text: String) {
        let (key, model) = {
            let s = self.store.lock();
            (s.gemini_key(), s.chatbot_model.clone())
        };
        let context = match &lock(&self.shared).track {
            Some(t) => format!("Currently playing: \"{}\" by {}, from the album \"{}\".", t.title, t.artist, t.album),
            None => "Nothing is currently playing.".to_string(),
        };
        push_chat(&self.shared, &self.ctx, format!("You: {text}"));
        let (agent, shared, ctx, tx) = (self.agent.clone(), self.shared.clone(), self.ctx.clone(), self.tx.clone());
        std::thread::spawn(move || {
            if let Some(mood) = chat::mood_intent(&text) {
                if key.is_empty() {
                    push_chat(&shared, &ctx, "Museek: Mood requests use the chatbot — add a Gemini API key in Customize → Account first.".into());
                    return;
                }
                let label = if mood.is_empty() { "something you'd enjoy".to_string() } else { format!("“{mood}”") };
                push_chat(&shared, &ctx, format!("Museek: Finding songs for {label}…"));
                let songs = chat::suggest_songs(&agent, &key, &model, &mood, 5);
                if songs.is_empty() {
                    push_chat(&shared, &ctx, "Museek: I couldn't come up with songs for that — try describing it differently.".into());
                } else {
                    let _ = tx.send(Cmd::PlaySuggestions(songs));
                }
                return;
            }
            let answer = chat::answer(&agent, &key, &model, &context, &text);
            push_chat(&shared, &ctx, format!("Museek: {answer}"));
        });
    }

    /// "Play something chill": the first song plays, the rest are queued (Spotify). Other sources just get the ideas.
    fn play_suggestions(&mut self, songs: Vec<(String, String)>, windows: bool) {
        if self.source() == "local" {
            let (agent, tx, shared, ctx) = (self.agent.clone(), self.tx.clone(), self.shared.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let mut found: Vec<LocalTrack> = Vec::new();
                for (title, artist) in &songs {
                    if let Ok(mut hits) = audius::search(&agent, &format!("{title} {artist}")) {
                        if !hits.is_empty() {
                            found.push(hits.remove(0));
                        }
                    }
                }
                let msg = if found.is_empty() {
                    "Museek: I couldn't find those songs in the free catalog — try Discover, or add your own music.".to_string()
                } else {
                    format!("Museek: Playing {} songs from the free catalog:\n{}", found.len(), found.iter().map(|t| format!("• {} — {}", t.title, t.artist)).collect::<Vec<_>>().join("\n"))
                };
                push_chat(&shared, &ctx, msg);
                if !found.is_empty() {
                    let _ = tx.send(Cmd::LocalPlayList(found));
                }
            });
            return;
        }
        let list = songs.iter().map(|(t, a)| format!("• {t} — {a}")).collect::<Vec<_>>().join("\n");
        if windows || !self.spotify.is_signed_in() {
            push_chat(&self.shared, &self.ctx, format!("Museek: Here are some ideas (playing by name needs Spotify):\n{list}"));
            return;
        }
        let first = format!("{} {}", songs[0].0, songs[0].1);
        match self.spotify.search_and_play(&first) {
            Ok(Some(title)) => {
                std::thread::sleep(Duration::from_millis(800)); // let playback start so the queue accepts songs
                let mut queued = 0;
                for (t, a) in songs.iter().skip(1) {
                    if matches!(self.spotify.add_to_queue(&format!("{t} {a}")), Ok(Some(_))) {
                        queued += 1;
                    }
                }
                let extra = if queued > 0 { format!(" and queued {queued} more:\n{list}") } else { String::new() };
                push_chat(&self.shared, &self.ctx, format!("Museek: Playing {title}{extra}"));
                self.last_queue = Instant::now() - Duration::from_secs(60);
                self.refresh_soon();
            }
            _ => push_chat(&self.shared, &self.ctx, format!("Museek: I found ideas but couldn't start playback — is Spotify active on a device?\n{list}")),
        }
    }

    // ---------------------------------------------------------------------------- updates ----
    fn update_url(&self) -> String {
        let s = self.store.lock();
        if s.update_check_url.trim().is_empty() { updater::DEFAULT_UPDATE_URL.to_string() } else { s.update_check_url.trim().to_string() }
    }

    fn start_update_check(&mut self, manual: bool) {
        let url = self.update_url();
        let (agent, shared, ctx) = (self.agent.clone(), self.shared.clone(), self.ctx.clone());
        if manual {
            lock(&shared).update_msg = "Checking for updates…".into();
        }
        std::thread::spawn(move || {
            let result = updater::check(&agent, &url);
            {
                let mut sh = lock(&shared);
                match result {
                    Ok(Some(info)) => {
                        sh.update_msg = format!("Version {} is available.", info.version);
                        sh.toast(format!("Update {} available — Customize → Updates", info.version));
                        sh.update = Some(info);
                    }
                    Ok(None) => {
                        sh.update = None;
                        if manual {
                            sh.update_msg = format!("You're up to date (v{}).", updater::current_version());
                            sh.toast("You're up to date");
                        }
                    }
                    Err(e) => {
                        if manual {
                            sh.update_msg = e.clone();
                            sh.toast(e);
                        }
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    fn start_install(&mut self) {
        let Some(info) = lock(&self.shared).update.clone() else { return };
        let (agent, shared, ctx) = (self.agent.clone(), self.shared.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (s2, c2) = (shared.clone(), ctx.clone());
            let progress = move |pct: u32| {
                lock(&s2).update_msg = format!("Downloading… {pct}%");
                c2.request_repaint();
            };
            let result = updater::install(&agent, &info, &progress);
            {
                let mut sh = lock(&shared);
                match result {
                    Ok(()) => {
                        sh.update_msg = "Update installed — restarting…".into();
                        sh.quit = true;
                    }
                    Err(e) => {
                        sh.update_msg = e.clone();
                        sh.toast(e);
                    }
                }
            }
            ctx.request_repaint();
        });
    }
}


// ===================================================================== built-in player ====
const LOCAL_CAPS: Caps = Caps { queue: true, like: true, search: true, volume: true, volume_keys: false, shuffle_repeat: true, seek: true };

impl Hub {
    fn local_publish_lists(&self) {
        let mut sh = lock(&self.shared);
        sh.library = Arc::new(self.library.clone());
        sh.favorites = Arc::new(self.favorites.clone());
        sh.discover = Arc::new(self.discover.clone());
        drop(sh);
        self.ctx.request_repaint();
    }

    fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|t| t.id == id)
    }

    fn local_toggle_favorite(&mut self, t: LocalTrack) {
        if let Some(pos) = self.favorites.iter().position(|x| x.id == t.id) {
            self.favorites.remove(pos);
            self.toast("Removed from favourites");
        } else {
            self.favorites.insert(0, t);
            self.toast("Added to favourites");
        }
        local::save_favorites(&self.favorites);
        self.local_publish_lists();
        let liked = self.current.as_ref().map_or(false, |c| self.is_favorite(&c.id));
        lock(&self.shared).liked = liked;
    }

    /// Start playing one track (file: straight away; online: download first, then play).
    fn local_start(&mut self, t: LocalTrack) {
        self.gen += 1;
        let gen = self.gen;
        self.art_pending = None;
        self.loading = false;
        self.finished = false;
        self.current = Some(t.clone());
        if t.id.starts_with("spotify:track:") {
            self.local_start_native(t, gen);
            return;
        }
        // a file / Audius track: make sure the native engine is quiet
        if let Some(n) = &self.native {
            n.send(NCmd::Stop);
        }
        self.nat_playing = false;
        if let Some(p) = &t.path {
            let path = std::path::PathBuf::from(p);
            if !path.exists() {
                self.toast("That file has been moved or deleted.");
                let _ = self.audio_tx.send(audio::AudioCmd::Stop);
            } else {
                self.art_pending = local::read_cover(&path);
                let _ = self.audio_tx.send(audio::AudioCmd::Load { input: audio::AudioInput::File(path), gen });
            }
        } else if let Some(sid) = t.stream_id.clone() {
            self.loading = true;
            let _ = self.audio_tx.send(audio::AudioCmd::Stop);
            let (agent, tx) = (self.dl_agent.clone(), self.tx.clone());
            std::thread::spawn(move || match audius::download(&agent, &sid) {
                Ok(bytes) => {
                    let _ = tx.send(Cmd::LocalBytes(gen, Arc::new(bytes)));
                }
                Err(e) => {
                    let _ = tx.send(Cmd::LocalFailed(gen, format!("Couldn't load the song: {e}")));
                }
            });
        }
        let liked = self.is_favorite(&t.id);
        lock(&self.shared).liked = liked;
        self.next_poll = Instant::now();
    }

    fn local_advance(&mut self, auto: bool) {
        match self.queue.advance(auto) {
            Some(t) => self.local_start(t),
            None => {
                // end of the queue: the last song stays on screen, stopped
                self.finished = true;
                self.loading = false;
                self.next_poll = Instant::now();
            }
        }
    }

    fn local_play_list(&mut self, list: Vec<LocalTrack>, start_id: Option<&str>, shuffle: bool) {
        self.fail_streak = 0;
        match self.queue.start(&list, start_id, shuffle) {
            Some(t) => self.local_start(t),
            None => self.toast("Nothing to play yet — add some music first."),
        }
    }

    fn poll_local(&mut self) {
        let st = self.audio.clone();
        let dur = st.duration_ms.load(Ordering::Relaxed);
        let native = self.native_active();
        let pos = self.eng_position();
        let playing = self.eng_playing();
        let track = self.current.as_ref().map(|t| Track {
            id: t.id.clone(),
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            duration_ms: if dur > 0 && !t.id.starts_with("spotify:") { dur } else { t.duration_ms },
            progress_ms: pos,
            playing,
            art_url: t.art_url.clone(),
            shuffle: self.queue.shuffle,
            repeat: self.queue.repeat.clone(),
            volume: Some((self.volume * 100.0).round() as u32),
        });
        let status = if native {
            if let Some(e) = &self.nat_error {
                format!("Native player: {e}")
            } else if self.nat_logging_in {
                "Signing in to Spotify (native)…".to_string()
            } else if self.loading {
                "Loading…".to_string()
            } else if self.nat_ready {
                "Spotify · native player".to_string()
            } else {
                "Spotify · native player — signs in when you press play".to_string()
            }
        } else if st.no_device.load(Ordering::Relaxed) {
            "No audio output device found".to_string()
        } else if self.loading {
            "Loading…".to_string()
        } else if self.current.is_some() {
            format!("Built-in player · {} songs in your library", self.library.len())
        } else {
            "Built-in player — add music or search Discover".to_string()
        };
        let art = self.art_pending.take();
        self.publish(track, LOCAL_CAPS, status, art);
        let cur_id = self.current.as_ref().map(|c| c.id.clone()).unwrap_or_default();
        let fav = !cur_id.is_empty() && self.is_favorite(&cur_id);
        let upcoming = self.queue.upcoming(8);
        let nat_state = if native {
            Some(if let Some(e) = &self.nat_error {
                format!("native-error:{e}")
            } else if self.nat_logging_in {
                "native-login".to_string()
            } else if self.nat_ready {
                "native-ready".to_string()
            } else {
                "native-idle".to_string()
            })
        } else {
            None
        };
        let mut sh = lock(&self.shared);
        sh.queue = upcoming;
        sh.liked = if cur_id.starts_with("spotify:") { sh.sp_liked.iter().any(|x| x.id == cur_id) } else { fav };
        if let Some(state) = nat_state {
            sh.sp_player = state;
            sh.sp_engine = "native".into();
        }
    }

    /// Handles the built-in player's own commands (any source) and the generic playback commands while it is the active source.
    /// Returns the command back when it isn't one of those, so the normal handler can deal with it.
    fn handle_local(&mut self, cmd: Cmd, local_src: bool) -> Option<Cmd> {
        match cmd {
            Cmd::LocalAddFolder => {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Choose your music folder").pick_folder() {
                        let _ = tx.send(Cmd::LocalAddPaths(vec![dir]));
                    }
                });
                None
            }
            Cmd::LocalAddFiles => {
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    if let Some(files) = rfd::FileDialog::new().set_title("Choose songs").add_filter("Audio", &["mp3", "flac", "wav", "ogg", "oga", "m4a", "aac", "mp4"]).pick_files() {
                        let _ = tx.send(Cmd::LocalAddPaths(files));
                    }
                });
                None
            }
            Cmd::LocalAddPaths(paths) => {
                lock(&self.shared).library_msg = "Scanning your music…".into();
                self.ctx.request_repaint();
                let known: HashSet<String> = self.library.iter().map(|t| t.id.clone()).collect();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let tracks: Vec<LocalTrack> = local::collect(&paths)
                        .iter()
                        .filter(|p| !known.contains(&p.to_string_lossy().to_string()))
                        .map(|p| local::track_from_path(p))
                        .collect();
                    let _ = tx.send(Cmd::LocalScanDone(tracks));
                });
                None
            }
            Cmd::LocalScanDone(tracks) => {
                let added = tracks.len();
                self.library.extend(tracks);
                local::sort_library(&mut self.library);
                local::save_library(&self.library);
                self.local_publish_lists();
                lock(&self.shared).library_msg = format!("{} songs in your library ({} added)", self.library.len(), added);
                None
            }
            Cmd::LocalRemove(id) => {
                self.library.retain(|t| t.id != id);
                local::save_library(&self.library);
                self.local_publish_lists();
                None
            }
            Cmd::LocalPlay { list, id } => {
                let source = match list {
                    0 => self.library.clone(),
                    1 => self.favorites.clone(),
                    _ => self.discover.clone(),
                };
                let shuffle = self.queue.shuffle;
                self.local_play_list(source, Some(&id), shuffle);
                None
            }
            Cmd::LocalPlayAll(shuffle) => {
                let list = self.library.clone();
                self.local_play_list(list, None, shuffle);
                None
            }
            Cmd::LocalPlayList(list) => {
                self.local_play_list(list, None, false);
                None
            }
            Cmd::LocalSearch(q) => {
                lock(&self.shared).discover_msg = "Searching…".into();
                self.ctx.request_repaint();
                let (agent, tx) = (self.agent.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let _ = match audius::search(&agent, &q) {
                        Ok(v) => {
                            let msg = if v.is_empty() { format!("No results for “{q}”") } else { format!("{} results for “{q}”", v.len()) };
                            tx.send(Cmd::LocalDiscover(v, msg))
                        }
                        Err(e) => tx.send(Cmd::LocalDiscover(Vec::new(), format!("Search failed: {e}"))),
                    };
                });
                None
            }
            Cmd::LocalTrending => {
                lock(&self.shared).discover_msg = "Loading trending…".into();
                self.ctx.request_repaint();
                let (agent, tx) = (self.agent.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let _ = match audius::trending(&agent) {
                        Ok(v) => tx.send(Cmd::LocalDiscover(v, "Trending right now".into())),
                        Err(e) => tx.send(Cmd::LocalDiscover(Vec::new(), format!("Couldn't load trending: {e}"))),
                    };
                });
                None
            }
            Cmd::LocalDiscover(tracks, msg) => {
                self.discover = tracks;
                lock(&self.shared).discover_msg = msg;
                self.local_publish_lists();
                None
            }
            Cmd::LocalFavorite(t) => {
                self.local_toggle_favorite(t);
                None
            }
            Cmd::LocalEnded(gen) => {
                if gen == self.gen {
                    self.fail_streak = 0;
                    self.local_advance(true);
                }
                None
            }
            Cmd::LocalFailed(gen, msg) => {
                if gen == self.gen {
                    self.toast(msg);
                    self.loading = false;
                    self.fail_streak += 1;
                    if self.fail_streak < 3 {
                        self.local_advance(true);
                    } else {
                        self.finished = true;
                        self.next_poll = Instant::now();
                    }
                }
                None
            }
            Cmd::LocalBytes(gen, bytes) => {
                if gen == self.gen {
                    self.loading = false;
                    let _ = self.audio_tx.send(audio::AudioCmd::Load { input: audio::AudioInput::Bytes(bytes), gen });
                    self.next_poll = Instant::now() + Duration::from_millis(300);
                }
                None
            }

            // ---- generic controls, only while the built-in player is the active source ----
            Cmd::PlayPause if local_src => {
                if self.current.is_none() {
                    let list = self.library.clone();
                    self.local_play_list(list, None, self.queue.shuffle);
                } else if self.eng_playing() {
                    self.eng_pause();
                } else if self.finished {
                    if let Some(t) = self.current.clone() {
                        self.local_start(t);
                    }
                } else if !self.loading {
                    self.eng_resume();
                }
                self.refresh_soon();
                None
            }
            Cmd::Next if local_src => {
                match self.queue.advance(false) {
                    Some(t) => self.local_start(t),
                    None => self.toast("That's the end of the queue."),
                }
                None
            }
            Cmd::Prev if local_src => {
                if self.eng_position() > 3000 {
                    self.eng_seek(0);
                    self.refresh_soon();
                } else if let Some(t) = self.queue.back() {
                    self.local_start(t);
                }
                None
            }
            Cmd::Seek(ms) if local_src => {
                {
                    let mut sh = lock(&self.shared);
                    if let Some(t) = sh.track.as_mut() {
                        t.progress_ms = ms;
                    }
                    sh.polled_at = Instant::now();
                }
                self.eng_seek(ms);
                self.refresh_soon();
                None
            }
            Cmd::SetVolume(p) if local_src => {
                let p = p.min(200);
                self.eng_volume(p as f32 / 100.0);
                if let Some(t) = lock(&self.shared).track.as_mut() {
                    t.volume = Some(p);
                }
                self.toast(if p > 100 { format!("Volume {p}% (boost)") } else { format!("Volume {p}%") });
                None
            }
            Cmd::VolumeStep(delta) if local_src => {
                let p = ((self.volume * 100.0).round() as i32 + delta).clamp(0, 200) as u32;
                self.eng_volume(p as f32 / 100.0);
                if let Some(t) = lock(&self.shared).track.as_mut() {
                    t.volume = Some(p);
                }
                self.toast(if p > 100 { format!("Volume {p}% (boost)") } else { format!("Volume {p}%") });
                None
            }
            Cmd::ToggleShuffle if local_src => {
                let on = !self.queue.shuffle;
                self.queue.set_shuffle(on);
                self.refresh_soon();
                None
            }
            Cmd::CycleRepeat if local_src => {
                self.queue.repeat = match self.queue.repeat.as_str() {
                    "off" => "context".into(),
                    "context" => "track".into(),
                    _ => "off".into(),
                };
                self.refresh_soon();
                None
            }
            Cmd::ToggleLike if local_src => {
                if let Some(t) = self.current.clone() {
                    if t.id.starts_with("spotify:") {
                        let liked = lock(&self.shared).sp_liked.iter().any(|x| x.id == t.id);
                        self.handle(Cmd::SpSaved { id: t.id.clone(), saved: !liked });
                    } else {
                        self.local_toggle_favorite(t);
                    }
                }
                None
            }

            // ---- native Spotify engine events ----
            Cmd::NativeEvent(ev) => {
                match ev {
                    NativeEvent::LoggedIn => {
                        self.nat_ready = true;
                        self.nat_logging_in = false;
                        self.nat_error = None;
                        if let Some((gen, b62)) = self.nat_pending.take() {
                            if gen == self.gen {
                                self.nat_loaded_at = Instant::now();
                                if let Some(n) = &self.native {
                                    n.send(NCmd::Load { base62: b62, pos_ms: 0 });
                                }
                            }
                        }
                    }
                    NativeEvent::LoginFailed(e) => {
                        self.nat_logging_in = false;
                        self.loading = false;
                        self.nat_pending = None;
                        self.nat_error = Some(e.chars().take(90).collect());
                    }
                    NativeEvent::Playing(p) => {
                        self.loading = false;
                        self.finished = false;
                        self.nat_playing = true;
                        self.nat_pos_ms = p as u64;
                        self.nat_pos_at = Instant::now();
                        self.fail_streak = 0;
                    }
                    NativeEvent::Paused(p) => {
                        self.nat_playing = false;
                        self.nat_pos_ms = p as u64;
                        self.nat_pos_at = Instant::now();
                    }
                    NativeEvent::Stopped => self.nat_playing = false,
                    NativeEvent::Ended => {
                        // the old song's "ended" can arrive just after we loaded the next one: ignore those
                        if self.cur_native() && self.nat_loaded_at.elapsed() > Duration::from_secs(2) {
                            self.nat_playing = false;
                            self.local_advance(true);
                        }
                    }
                    NativeEvent::Unavailable => {
                        if self.cur_native() {
                            self.toast("That song isn't available to play.");
                            self.fail_streak += 1;
                            if self.fail_streak < 3 {
                                self.local_advance(true);
                            } else {
                                self.loading = false;
                            }
                        }
                    }
                }
                self.next_poll = Instant::now();
                None
            }
            Cmd::NativeRetry => {
                self.nat_error = None;
                if let Some(n) = &self.native {
                    self.nat_logging_in = true;
                    n.send(NCmd::Login);
                }
                self.next_poll = Instant::now();
                None
            }
            Cmd::AddToQueue(q) if local_src => {
                let needle = q.to_lowercase();
                let hit = self
                    .library
                    .iter()
                    .chain(self.favorites.iter())
                    .chain(self.discover.iter())
                    .find(|t| format!("{} {}", t.title, t.artist).to_lowercase().contains(&needle))
                    .cloned();
                match hit {
                    Some(t) => {
                        self.toast(format!("Added: {}", t.title));
                        self.queue.push(t);
                        self.refresh_soon();
                    }
                    None => self.toast("Not in your library or search results — try Discover."),
                }
                None
            }
            Cmd::SearchPlay(q) if local_src => {
                let needle = q.to_lowercase();
                let hit = self.library.iter().find(|t| format!("{} {}", t.title, t.artist).to_lowercase().contains(&needle)).cloned();
                if let Some(t) = hit {
                    let list = vec![t];
                    self.local_play_list(list, None, false);
                } else {
                    let (agent, tx) = (self.agent.clone(), self.tx.clone());
                    std::thread::spawn(move || {
                        if let Ok(mut v) = audius::search(&agent, &q) {
                            if !v.is_empty() {
                                let _ = tx.send(Cmd::LocalPlayList(vec![v.remove(0)]));
                            }
                        }
                    });
                }
                None
            }
            other => Some(other),
        }
    }
}


// ============================================================ Spotify playing inside Museek ====
impl Hub {
    /// True when Spotify plays through the official web player (Museek's hidden engine or a browser tab).
    fn sp_inapp(&self) -> bool {
        self.store.lock().spotify_engine_kind() == "web"
    }

    fn sp_push_token(&mut self) {
        if let Some((token, expires)) = self.spotify.fresh_token(300) {
            if let Some(h) = &self.sp_host {
                h.set_token(token, expires);
            }
        }
    }

    /// Makes sure the little local server exists and the player page is open: in Museek's own hidden engine when possible,
    /// otherwise in the browser. Re-opening is rate-limited to once per 20 s.
    fn sp_start_player(&mut self, open_page: bool) -> bool {
        if self.sp_host.is_none() {
            match spplayer::SpHost::start() {
                Ok(h) => self.sp_host = Some(h),
                Err(e) => {
                    self.toast(format!("Couldn't start the player: {e}"));
                    return false;
                }
            }
        }
        self.sp_push_token();
        let ready = matches!(self.sp_host.as_ref().map(|h| h.status()), Some(spplayer::HostStatus::Ready));
        if open_page {
            self.sp_idle_closed = false;
        }
        if open_page && !ready && self.sp_opened.map_or(true, |t| t.elapsed() > Duration::from_secs(20)) {
            let url = self.sp_host.as_ref().map(|h| h.url()).unwrap_or_default();
            let want_embedded = self.store.lock().spotify_embedded && !self.sp_embedded_failed;
            let mut used_embedded = false;
            if want_embedded {
                match &self.sp_embedded {
                    Some(e) => {
                        e.navigate(url.clone());
                        used_embedded = true;
                    }
                    None => match embedded::EmbeddedPlayer::start(url.clone()) {
                        Ok(e) => {
                            self.sp_embedded = Some(e);
                            used_embedded = true;
                        }
                        Err(e) => {
                            util::log(format!("built-in engine unavailable: {e}"));
                            self.sp_embedded_failed = true;
                            self.toast("The built-in engine isn't available — using your browser instead.");
                        }
                    },
                }
            }
            if !used_embedded {
                let _ = webbrowser::open(&url);
            }
            self.sp_opened = Some(Instant::now());
        }
        true
    }

    /// Called on every Spotify poll: keeps the player page supplied with a fresh token, publishes its status and
    /// runs a play request that was waiting for it.
    fn sp_tick(&mut self) {
        let state: String;
        if !self.sp_inapp() {
            state = "off".into();
        } else if !self.spotify.has_streaming_scope() {
            state = "reauth".into();
        } else {
            if self.sp_host.is_some() {
                self.sp_push_token();
            }
            state = match self.sp_host.as_ref().map(|h| h.status()) {
                None => "idle".into(),
                Some(spplayer::HostStatus::Starting) => "starting".into(),
                Some(spplayer::HostStatus::Ready) => "ready".into(),
                Some(spplayer::HostStatus::Lost) => if self.sp_idle_closed { "idle".into() } else { "lost".into() },
                Some(spplayer::HostStatus::Error(e)) => format!("error:{e}"),
            };
            // the built-in engine can't pass Spotify's DRM check (or never came up): use the browser instead
            if self.sp_embedded.is_some() && !self.sp_embedded_failed {
                let drm_problem = state.starts_with("error:") && state.contains("DRM");
                let stuck = state == "starting" && self.sp_opened.map_or(false, |t| t.elapsed() > Duration::from_secs(30));
                let died = self.sp_embedded.as_ref().map_or(false, |e| e.exited()) && state != "ready";
                if drm_problem || stuck || died {
                    self.sp_embedded_failed = true;
                    if let Some(h) = &self.sp_host {
                        h.clear_error();
                    }
                    self.sp_opened = None;
                    self.toast("The built-in engine can't play Spotify on this PC — using your browser instead.");
                    self.sp_start_player(true);
                }
            }
        }
        // Free the memory of the hidden engine after 5 idle minutes; it restarts by itself on the next play.
        let playing_now = lock(&self.shared).track.as_ref().map_or(false, |t| t.playing);
        if playing_now {
            self.sp_idle_since = None;
        } else if self.sp_idle_since.is_none() {
            self.sp_idle_since = Some(Instant::now());
        }
        if self.sp_embedded.is_some() && state == "ready" && self.sp_idle_since.map_or(false, |t| t.elapsed() > Duration::from_secs(300)) {
            util::log("closing the idle Spotify engine to free memory");
            self.sp_embedded = None; // dropping it stops the helper process
            self.sp_idle_closed = true;
            self.sp_opened = None;
        }
        {
            let engine = if self.sp_embedded.is_some() && !self.sp_embedded_failed { "built-in" } else { "browser" };
            let mut sh = lock(&self.shared);
            sh.sp_player = state.clone();
            sh.sp_engine = engine.to_string();
        }
        if state == "ready" {
            if let Some(req) = self.sp_pending.take() {
                self.sp_play_request(req);
            }
        }
    }

    fn sp_play_request(&mut self, req: SpPlay) {
        if !self.sp_inapp() {
            let r = self.spotify.play(None, req.uris, req.context.as_deref(), req.offset.as_deref());
            self.report(r);
            return;
        }
        if !self.spotify.has_streaming_scope() {
            self.toast("Sign in to Spotify again to play inside Museek (Customize → Account).");
            return;
        }
        if !self.sp_start_player(false) {
            return;
        }
        let device = self.sp_host.as_ref().and_then(|h| h.device());
        match device {
            Some(d) => {
                let r = self.spotify.play(Some(&d), req.uris, req.context.as_deref(), req.offset.as_deref());
                self.report(r);
            }
            None => {
                self.sp_pending = Some(req);
                self.sp_start_player(true);
                self.toast("Opening the Museek player tab — it plays as soon as it says Ready.");
            }
        }
    }
}


// =========================================================== native Spotify engine (optional) ====
impl Hub {
    /// Spotify source + "native" engine chosen + this build includes it.
    fn native_active(&self) -> bool {
        if !native::AVAILABLE {
            return false;
        }
        let s = self.store.lock();
        s.music_source == "spotify" && s.spotify_engine_kind() == "native"
    }

    fn cur_native(&self) -> bool {
        self.current.as_ref().map_or(false, |t| t.id.starts_with("spotify:"))
    }

    fn nat_position(&self) -> u64 {
        if self.nat_playing { self.nat_pos_ms + self.nat_pos_at.elapsed().as_millis() as u64 } else { self.nat_pos_ms }
    }

    fn eng_playing(&self) -> bool {
        if self.cur_native() { self.nat_playing } else { self.audio.playing.load(Ordering::Relaxed) }
    }

    fn eng_position(&self) -> u64 {
        if self.cur_native() { self.nat_position() } else { self.audio.position_ms.load(Ordering::Relaxed) }
    }

    fn eng_pause(&mut self) {
        if self.cur_native() {
            self.nat_pos_ms = self.nat_position();
            self.nat_playing = false;
            if let Some(n) = &self.native {
                n.send(NCmd::Pause);
            }
        } else {
            let _ = self.audio_tx.send(audio::AudioCmd::Pause);
        }
    }

    fn eng_resume(&mut self) {
        if self.cur_native() {
            self.nat_pos_at = Instant::now();
            self.nat_playing = true;
            if let Some(n) = &self.native {
                n.send(NCmd::Play);
            }
        } else {
            let _ = self.audio_tx.send(audio::AudioCmd::Resume);
        }
    }

    fn eng_seek(&mut self, ms: u64) {
        if self.cur_native() {
            self.nat_pos_ms = ms;
            self.nat_pos_at = Instant::now();
            if let Some(n) = &self.native {
                n.send(NCmd::Seek(ms as u32));
            }
        } else {
            let _ = self.audio_tx.send(audio::AudioCmd::Seek(ms));
        }
    }

    /// `v`: 1.0 = 100 %, up to 2.0 = 200 % (the built-in player can boost; the native Spotify engine tops out at 100 %).
    fn eng_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 2.0);
        let _ = self.audio_tx.send(audio::AudioCmd::Volume(audio::gain_for(self.volume)));
        if let Some(n) = &self.native {
            n.send(NCmd::Volume(self.volume.min(1.0)));
        }
    }

    /// Plays a Spotify track on the native engine (signing in first when needed).
    fn local_start_native(&mut self, t: LocalTrack, gen: u64) {
        let _ = self.audio_tx.send(audio::AudioCmd::Stop);
        self.loading = true;
        self.nat_playing = false;
        self.nat_pos_ms = 0;
        self.nat_loaded_at = Instant::now();
        let b62 = t.id.rsplit(':').next().unwrap_or("").to_string();
        if self.native.is_none() {
            match native::Native::start(self.tx.clone()) {
                Ok(n) => self.native = Some(n),
                Err(e) => {
                    self.loading = false;
                    self.nat_error = Some(e.to_string().chars().take(90).collect());
                    return;
                }
            }
        }
        if self.nat_ready {
            if let Some(n) = &self.native {
                n.send(NCmd::Volume(self.volume));
                n.send(NCmd::Load { base62: b62, pos_ms: 0 });
            }
        } else {
            self.nat_pending = Some((gen, b62));
            if !self.nat_logging_in {
                self.nat_logging_in = true;
                self.nat_error = None;
                if let Some(n) = &self.native {
                    n.send(NCmd::Login);
                }
                self.toast("Signing in to Spotify — approve it in the browser window (first time only).");
            }
        }
        self.next_poll = Instant::now();
    }
}


// ================================================================================ Discord status ====
impl Hub {
    /// Keeps the Discord "Listening to Museek" status in step with what is playing (off unless enabled in Settings).
    fn discord_tick(&mut self) {
        let (enabled, hide_paused, custom_id) = {
            let s = self.store.lock();
            (s.discord_enabled, s.discord_hide_paused, s.discord_app_id.trim().to_string())
        };
        let app_id = if custom_id.is_empty() { discord::DEFAULT_APP_ID.to_string() } else { custom_id };
        if !enabled || app_id.is_empty() {
            self.discord = None; // dropping it clears the status
            self.discord_last = None;
            return;
        }
        if self.discord.is_none() || self.discord_app != app_id {
            self.discord = Some(discord::Discord::start(app_id.clone()));
            self.discord_app = app_id;
            self.discord_last = None;
        }
        let wanted: Option<discord::Presence> = {
            let sh = lock(&self.shared);
            match &sh.track {
                Some(t) if t.playing || !hide_paused => {
                    let elapsed = (t.progress_ms / 1000) as i64 + if t.playing { sh.polled_at.elapsed().as_secs() as i64 } else { 0 };
                    Some(discord::Presence {
                        title: t.title.clone(),
                        artist: t.artist.clone(),
                        art_url: t.art_url.clone().filter(|u| u.starts_with("http")),
                        start_unix: if t.playing { Some(util::now_unix() - elapsed) } else { None },
                        paused: !t.playing,
                    })
                }
                _ => None,
            }
        };
        let changed = match (&wanted, &self.discord_last) {
            (None, None) => false,
            (Some(a), Some(b)) => {
                a.title != b.title
                    || a.artist != b.artist
                    || a.paused != b.paused
                    || a.art_url != b.art_url
                    || (a.start_unix.unwrap_or(0) - b.start_unix.unwrap_or(0)).abs() > 3
            }
            _ => true,
        };
        if changed {
            if let Some(d) = &self.discord {
                match &wanted {
                    Some(p) => d.set(p.clone()),
                    None => d.clear(),
                }
            }
            self.discord_last = wanted;
        }
    }
}
