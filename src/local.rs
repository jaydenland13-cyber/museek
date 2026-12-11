//! Built-in player data: the music library (files you add), favourites, tag reading and the play queue.
//! The audio itself is in audio.rs; the glue that runs it is in hub.rs.
use crate::model::{LocalTrack, QueueItem};
use crate::util;
use lofty::prelude::*;
use rand::seq::SliceRandom;
use std::path::{Path, PathBuf};

const EXTENSIONS: [&str; 8] = ["mp3", "flac", "wav", "ogg", "oga", "m4a", "aac", "mp4"];

pub fn is_audio(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).map_or(false, |e| {
        let e = e.to_lowercase();
        EXTENSIONS.iter().any(|x| *x == e)
    })
}

/// Files, and every audio file inside the folders (recursively).
pub fn collect(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        walk(p, 0, &mut out);
    }
    out
}

fn walk(p: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if out.len() > 100_000 || depth > 14 {
        return;
    }
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            entries.sort();
            for e in entries {
                walk(&e, depth + 1, out);
            }
        }
    } else if is_audio(p) {
        out.push(p.to_path_buf());
    }
}

/// Title / artist / album / length from the file's tags, falling back to "Artist - Title" in the file name.
pub fn track_from_path(path: &Path) -> LocalTrack {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Unknown").to_string();
    let (mut artist, mut title) = match stem.split_once(" - ") {
        Some((a, b)) => (a.trim().to_string(), b.trim().to_string()),
        None => (String::new(), stem.clone()),
    };
    let mut album = String::new();
    let mut duration_ms = 0u64;
    if let Ok(tagged) = lofty::read_from_path(path) {
        duration_ms = tagged.properties().duration().as_millis() as u64;
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(v) = tag.title() {
                if !v.trim().is_empty() {
                    title = v.to_string();
                }
            }
            if let Some(v) = tag.artist() {
                if !v.trim().is_empty() {
                    artist = v.to_string();
                }
            }
            if let Some(v) = tag.album() {
                album = v.to_string();
            }
        }
    }
    let p = path.to_string_lossy().to_string();
    LocalTrack {
        id: p.clone(),
        title,
        artist: if artist.is_empty() { "Unknown artist".into() } else { artist },
        album,
        duration_ms,
        path: Some(p),
        stream_id: None,
        art_url: None,
    }
}

/// Embedded cover art, or cover.jpg / folder.jpg next to the file.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    if let Ok(tagged) = lofty::read_from_path(path) {
        if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
            if let Some(pic) = tag.pictures().first() {
                return Some(pic.data().to_vec());
            }
        }
    }
    let dir = path.parent()?;
    for name in ["cover.jpg", "cover.png", "folder.jpg", "folder.png", "front.jpg", "album.jpg"] {
        if let Ok(bytes) = std::fs::read(dir.join(name)) {
            return Some(bytes);
        }
    }
    None
}

pub fn sort_library(v: &mut [LocalTrack]) {
    v.sort_by_key(|t| (t.artist.to_lowercase(), t.album.to_lowercase(), t.title.to_lowercase()));
}

// ------------------------------------------------------------------------ persistence ----
fn library_path() -> PathBuf {
    util::base_dir().join("library.json")
}
fn favorites_path() -> PathBuf {
    util::base_dir().join("favorites.json")
}

fn load(path: PathBuf) -> Vec<LocalTrack> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(path: PathBuf, list: &[LocalTrack]) {
    if let Ok(json) = serde_json::to_string(list) {
        if let Err(e) = std::fs::write(path, json) {
            util::log(format!("could not save a music list: {e}"));
        }
    }
}

pub fn load_library() -> Vec<LocalTrack> {
    // drop files that were deleted since last time
    load(library_path()).into_iter().filter(|t| t.path.as_ref().map_or(true, |p| Path::new(p).exists())).collect()
}
pub fn load_favorites() -> Vec<LocalTrack> {
    load(favorites_path())
}
pub fn save_library(list: &[LocalTrack]) {
    save(library_path(), list);
}
pub fn save_favorites(list: &[LocalTrack]) {
    save(favorites_path(), list);
}

// ------------------------------------------------------------------------------ queue ----
#[derive(Default)]
pub struct PlayQueue {
    pub items: Vec<LocalTrack>,
    pub index: usize,
    pub shuffle: bool,
    pub repeat: String, // off | context | track
}

impl PlayQueue {
    pub fn new() -> Self {
        PlayQueue { items: Vec::new(), index: 0, shuffle: false, repeat: "off".into() }
    }

    /// Replace the queue with `list`, starting at `start_id` (or the first / a random one when shuffling).
    pub fn start(&mut self, list: &[LocalTrack], start_id: Option<&str>, shuffle: bool) -> Option<LocalTrack> {
        if list.is_empty() {
            return None;
        }
        self.items = list.to_vec();
        self.shuffle = shuffle;
        let first = start_id.and_then(|id| self.items.iter().position(|t| t.id == id));
        if shuffle {
            self.items.shuffle(&mut rand::thread_rng());
            if let Some(id) = start_id {
                if let Some(p) = self.items.iter().position(|t| t.id == id) {
                    self.items.swap(0, p);
                }
            }
            self.index = 0;
        } else {
            self.index = first.unwrap_or(0);
        }
        self.items.get(self.index).cloned()
    }

    pub fn current(&self) -> Option<&LocalTrack> {
        self.items.get(self.index)
    }

    /// Next song. `auto` = the previous one ended by itself (so "repeat one" applies).
    pub fn advance(&mut self, auto: bool) -> Option<LocalTrack> {
        if auto && self.repeat == "track" {
            return self.current().cloned();
        }
        if self.index + 1 < self.items.len() {
            self.index += 1;
        } else if self.repeat == "context" && !self.items.is_empty() {
            if self.shuffle {
                self.items.shuffle(&mut rand::thread_rng());
            }
            self.index = 0;
        } else {
            return None;
        }
        self.items.get(self.index).cloned()
    }

    pub fn back(&mut self) -> Option<LocalTrack> {
        if self.index > 0 {
            self.index -= 1;
        }
        self.items.get(self.index).cloned()
    }

    pub fn upcoming(&self, n: usize) -> Vec<QueueItem> {
        self.items.iter().skip(self.index + 1).take(n).map(|t| QueueItem { title: t.title.clone(), artist: t.artist.clone(), duration_ms: t.duration_ms }).collect()
    }

    pub fn push(&mut self, t: LocalTrack) {
        self.items.push(t);
    }

    /// Turning shuffle on mixes what's still to come; turning it off just stops reshuffling.
    pub fn set_shuffle(&mut self, on: bool) {
        self.shuffle = on;
        if on && self.index + 1 < self.items.len() {
            let start = self.index + 1;
            self.items[start..].shuffle(&mut rand::thread_rng());
        }
    }
}
