//! The music thread ("hub"): owns Spotify / Windows media, polls the active one, runs commands from the UI, runs long jobs
//! (sign-in, chat, updates) on helper threads, and publishes everything to `Shared`. The UI is only woken up when something
//! actually changed, so an idle overlay costs ~nothing.
use crate::model::*;
use crate::settings::Store;
use crate::spotify::{self, Spotify};
use crate::winmedia::WinMedia;
use crate::{art, chat, eq, lyrics, sys, updater, util};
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
}

pub fn spawn(store: Arc<Store>, shared: SharedRef, ctx: egui::Context) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let tx2 = tx.clone();
    let _ = std::thread::Builder::new().name("museek-hub".into()).spawn(move || {
        sys::ro_init();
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
        };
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
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= self.next_poll {
                self.poll();
            }
        }
    }

    fn source(&self) -> String {
        let s = self.store.lock();
        if s.music_source == "windows" { "windows".into() } else { "spotify".into() }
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
                "Start Spotify on a device first (phone, PC or speaker).".to_string()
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
        if self.source() == "windows" {
            self.win.connect();
        } else {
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
        let windows = self.source() == "windows";
        if windows {
            self.poll_windows();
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
        let mut ms = if !visible || !playing { if windows { 6000 } else { 8000 } } else if windows { 3000 } else { poll_ms };
        if playing && remaining > 0 && remaining + 400 < ms {
            ms = (remaining + 400).max(500); // wake up when the song ends so the next one shows promptly
        }
        self.next_poll = Instant::now() + Duration::from_millis(ms);
        self.ctx.request_repaint();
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
                } else if let Some(v) = track.as_ref().and_then(|t| t.volume) {
                    let p = (v as i32 + delta).clamp(0, 100) as u32;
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
            let found = lyrics::fetch(&agent, &title, &artist, dur);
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
