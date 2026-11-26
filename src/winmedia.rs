//! Windows' media session (the same thing the volume pop-up uses): follows the Apple Music app for Windows, Apple Music /
//! YouTube Music in a browser, VLC… and controls them. No login. (WinRT through the `windows` crate.)
use crate::model::Track;
use crate::util;
use windows::core::Interface;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::{DataReader, IInputStream};

pub struct Snapshot {
    pub track: Track,
    pub art: Option<Vec<u8>>, // only when the song changed
}

pub struct WinMedia {
    mgr: Option<Manager>,
    last_art_key: String,
    pub app_name: Option<String>,
}

fn aumid(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string().to_lowercase()).unwrap_or_default()
}

fn is_apple(id: &str) -> bool {
    id.contains("apple") || id.contains("itunes")
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|st| st == Status::Playing).unwrap_or(false)
}

fn friendly_name(id: &str) -> String {
    let id = id.to_lowercase();
    for (needle, name) in [("applemusic", "Apple Music"), ("itunes", "iTunes"), ("spotify", "Spotify"), ("msedge", "Edge"), ("chrome", "Chrome"), ("firefox", "Firefox"), ("vlc", "VLC")] {
        if id.contains(needle) {
            return name.to_string();
        }
    }
    if id.contains("apple") && id.contains("music") {
        return "Apple Music".into();
    }
    id.split(['!', '_']).next().unwrap_or("media").trim_end_matches(".exe").to_string()
}

impl WinMedia {
    pub fn new() -> Self {
        Self { mgr: None, last_art_key: String::new(), app_name: None }
    }

    pub fn connect(&mut self) -> bool {
        if self.mgr.is_some() {
            return true;
        }
        match Manager::RequestAsync().and_then(|op| op.get()) {
            Ok(m) => {
                self.mgr = Some(m);
                true
            }
            Err(e) => {
                util::log(format!("Windows media controls unavailable: {e}"));
                false
            }
        }
    }

    /// Which app to follow: your filter (if set), else Apple Music first, else whatever is playing.
    fn pick(&self, filter: &str) -> Option<Session> {
        let mgr = self.mgr.as_ref()?;
        let list = mgr.GetSessions().ok()?;
        let mut sessions: Vec<Session> = Vec::new();
        for i in 0..list.Size().ok()? {
            if let Ok(s) = list.GetAt(i) {
                sessions.push(s);
            }
        }
        let filter = filter.trim().to_lowercase();
        if !filter.is_empty() && filter != "auto" {
            sessions.retain(|s| aumid(s).contains(&filter));
        }
        if sessions.is_empty() {
            return None;
        }
        let current_id = mgr.GetCurrentSession().ok().map(|s| aumid(&s));
        let pos = sessions
            .iter()
            .position(|s| is_apple(&aumid(s)) && is_playing(s))
            .or_else(|| sessions.iter().position(is_playing))
            .or_else(|| sessions.iter().position(|s| is_apple(&aumid(s))))
            .or_else(|| current_id.and_then(|c| sessions.iter().position(|s| aumid(s) == c)))
            .unwrap_or(0);
        Some(sessions.swap_remove(pos))
    }

    pub fn current(&mut self, filter: &str) -> Option<Snapshot> {
        let s = match self.pick(filter) {
            Some(s) => s,
            None => {
                self.app_name = None;
                return None;
            }
        };
        self.app_name = Some(friendly_name(&aumid(&s)));

        let props = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
        let title = props.Title().ok()?.to_string();
        if title.trim().is_empty() {
            return None;
        }
        let mut artist = props.Artist().map(|h| h.to_string()).unwrap_or_default();
        let mut album = props.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
        if album.is_empty() {
            if let Some((a, b)) = artist.split_once(" — ") {
                let (a, b) = (a.to_string(), b.to_string());
                artist = a;
                album = b;
            }
        }

        let info = s.GetPlaybackInfo().ok()?;
        let playing = info.PlaybackStatus().ok()? == Status::Playing;
        let tl = s.GetTimelineProperties().ok()?;
        let start = tl.StartTime().ok()?.Duration;
        let ticks_ms = |t: i64| (t.max(0) / 10_000) as u64;
        let duration_ms = ticks_ms(tl.EndTime().ok()?.Duration - start);
        let mut progress_ms = ticks_ms(tl.Position().ok()?.Duration - start);
        if playing {
            // the position is "as of" LastUpdatedTime (FILETIME ticks since 1601)
            let updated = tl.LastUpdatedTime().ok()?.UniversalTime;
            if updated > 0 {
                let now = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() / 100) as i64 + 116_444_736_000_000_000;
                progress_ms += ticks_ms(now - updated);
            }
        }
        if duration_ms > 0 {
            progress_ms = progress_ms.min(duration_ms);
        }

        let key = format!("{title}|{artist}|{album}");
        let art = if key != self.last_art_key {
            self.last_art_key = key.clone();
            thumbnail(&props)
        } else {
            None
        };

        let shuffle = info.IsShuffleActive().ok().and_then(|r| r.Value().ok()).unwrap_or(false);
        let repeat = match info.AutoRepeatMode().ok().and_then(|r| r.Value().ok()) {
            Some(MediaPlaybackAutoRepeatMode::Track) => "track",
            Some(MediaPlaybackAutoRepeatMode::List) => "context",
            _ => "off",
        };

        Some(Snapshot {
            track: Track { id: key, title, artist, album, duration_ms, progress_ms, playing, art_url: None, shuffle, repeat: repeat.into(), volume: None },
            art,
        })
    }

    // -------------------------------------------------------------------- controls ----
    pub fn toggle(&self, filter: &str) -> bool {
        self.pick(filter).and_then(|s| s.TryTogglePlayPauseAsync().ok()?.get().ok()).unwrap_or(false)
    }
    pub fn next(&self, filter: &str) -> bool {
        self.pick(filter).and_then(|s| s.TrySkipNextAsync().ok()?.get().ok()).unwrap_or(false)
    }
    pub fn previous(&self, filter: &str) -> bool {
        self.pick(filter).and_then(|s| s.TrySkipPreviousAsync().ok()?.get().ok()).unwrap_or(false)
    }
    pub fn seek(&self, filter: &str, ms: u64) -> bool {
        self.pick(filter)
            .and_then(|s| {
                let start = s.GetTimelineProperties().ok()?.StartTime().ok()?.Duration;
                s.TryChangePlaybackPositionAsync(start + ms as i64 * 10_000).ok()?.get().ok()
            })
            .unwrap_or(false)
    }
    pub fn set_shuffle(&self, filter: &str, on: bool) -> bool {
        self.pick(filter).and_then(|s| s.TryChangeShuffleActiveAsync(on).ok()?.get().ok()).unwrap_or(false)
    }
    pub fn cycle_repeat(&self, filter: &str, current: &str) -> bool {
        let next = match current {
            "off" => MediaPlaybackAutoRepeatMode::List,
            "context" => MediaPlaybackAutoRepeatMode::Track,
            _ => MediaPlaybackAutoRepeatMode::None,
        };
        self.pick(filter).and_then(|s| s.TryChangeAutoRepeatModeAsync(next).ok()?.get().ok()).unwrap_or(false)
    }
}

fn thumbnail(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8_000_000 {
        return None;
    }
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let load: windows::Foundation::IAsyncOperation<u32> = reader.LoadAsync(size).ok()?.cast().ok()?;
    load.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}
