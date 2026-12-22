//! Discord "Rich Presence" — shows "Listening to Museek" with the song on your Discord profile.
//!
//! It talks to the Discord app running on this PC through its local named pipe (no login, no server, nothing leaves your PC
//! except what Discord itself shows). It is OFF unless you turn it on in Settings. Updates are limited to one every few
//! seconds (Discord's rate limit) and only sent when something actually changed.
//!
//! Setup (once): create an application at https://discord.com/developers/applications, copy its "Application ID" into
//! 1585034259997917368 below (so friends need nothing) or into Settings → Discord. Optionally upload an art asset named `museek`
//! (Rich Presence → Art Assets); it is shown for songs that have no cover link (your own files).
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Your Discord application ID. Leave empty to require it in Settings.
pub const DEFAULT_APP_ID: &str = "1585034259997917368";

#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub title: String,
    pub artist: String,
    pub art_url: Option<String>,
    pub start_unix: Option<i64>,
    pub paused: bool,
}

enum Msg {
    Set(Presence),
    Clear,
    Quit,
}

pub struct Discord {
    tx: Sender<Msg>,
}

impl Discord {
    pub fn start(app_id: String) -> Discord {
        let (tx, rx) = channel::<Msg>();
        let _ = std::thread::Builder::new().name("museek-discord".into()).spawn(move || run(app_id, rx));
        Discord { tx }
    }
    pub fn set(&self, p: Presence) {
        let _ = self.tx.send(Msg::Set(p));
    }
    pub fn clear(&self) {
        let _ = self.tx.send(Msg::Clear);
    }
}

impl Drop for Discord {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Quit); // clears the status and stops the thread
    }
}

fn write_frame(f: &mut File, op: u32, payload: &str) -> std::io::Result<()> {
    let data = payload.as_bytes();
    let mut buf = Vec::with_capacity(8 + data.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
    buf.extend_from_slice(data);
    f.write_all(&buf)
}

fn read_frame(f: &mut File) -> std::io::Result<(u32, String)> {
    let mut head = [0u8; 8];
    f.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let mut body = vec![0u8; len.min(65_536)];
    f.read_exact(&mut body)?;
    Ok((op, String::from_utf8_lossy(&body).to_string()))
}

fn connect(app_id: &str) -> Option<File> {
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(mut f) = OpenOptions::new().read(true).write(true).open(&path) {
            let hello = json!({ "v": 1, "client_id": app_id }).to_string();
            if write_frame(&mut f, 0, &hello).is_ok() && read_frame(&mut f).is_ok() {
                return Some(f);
            }
        }
    }
    None
}

fn clip(s: &str, max: usize) -> String {
    let t: String = s.chars().take(max).collect();
    if t.chars().count() < 2 { format!("{t} ·") } else { t } // Discord needs at least 2 characters
}

fn send_activity(f: &mut File, p: Option<&Presence>, nonce: u64) -> std::io::Result<()> {
    let activity: Value = match p {
        None => Value::Null,
        Some(p) => {
            let artist = if p.artist.is_empty() { "Unknown artist".to_string() } else { p.artist.clone() };
            let mut a = json!({
                "type": 2, // "Listening to"
                "details": clip(&p.title, 128),
                "state": if p.paused { clip(&format!("Paused · {artist}"), 128) } else { clip(&artist, 128) },
                "assets": {
                    "large_image": p.art_url.clone().unwrap_or_else(|| "museek".to_string()),
                    "large_text": "Museek",
                },
            });
            if !p.paused {
                if let Some(start) = p.start_unix {
                    a["timestamps"] = json!({ "start": start });
                }
            }
            a
        }
    };
    let payload = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
        "nonce": nonce.to_string(),
    })
    .to_string();
    write_frame(f, 1, &payload)?;
    read_frame(f)?; // Discord answers every update; read it so the pipe never fills up
    Ok(())
}

fn run(app_id: String, rx: Receiver<Msg>) {
    let mut conn: Option<File> = None;
    let mut pending: Option<Option<Presence>> = None; // Some(None) = clear
    let mut last_sent: Option<Instant> = None;
    let mut retry_after = Instant::now();
    let mut nonce = 0u64;
    loop {
        let wait = if pending.is_some() { Duration::from_millis(500) } else { Duration::from_secs(3600) };
        match rx.recv_timeout(wait) {
            Ok(Msg::Set(p)) => pending = Some(Some(p)),
            Ok(Msg::Clear) => pending = Some(None),
            Ok(Msg::Quit) => {
                if let Some(f) = conn.as_mut() {
                    nonce += 1;
                    let _ = send_activity(f, None, nonce);
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(wanted) = pending.clone() else { continue };
        if last_sent.map_or(false, |t| t.elapsed() < Duration::from_secs(4)) || Instant::now() < retry_after {
            continue; // rate limit: try again shortly
        }
        if conn.is_none() {
            conn = connect(&app_id);
            if conn.is_none() {
                // Discord isn't running: drop this update (a fresh one comes with the next song change)
                pending = None;
                retry_after = Instant::now() + Duration::from_secs(15);
                continue;
            }
        }
        if let Some(f) = conn.as_mut() {
            nonce += 1;
            match send_activity(f, wanted.as_ref(), nonce) {
                Ok(()) => {
                    pending = None;
                    last_sent = Some(Instant::now());
                }
                Err(_) => {
                    conn = None; // Discord was closed: reconnect on the next update
                    retry_after = Instant::now() + Duration::from_secs(5);
                }
            }
        }
    }
}
