//! Small helpers shared by every module.
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

pub fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Percent-encodes everything except the RFC 3986 "unreserved" characters.
pub fn urlenc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

pub fn fmt_ms(ms: u64) -> String {
    let t = ms / 1000;
    format!("{}:{:02}", t / 60, t % 60)
}

pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Where settings.json, the Spotify login cache and logs live: next to the exe when that folder is writable (portable),
/// otherwise %APPDATA%\Museek.
pub fn base_dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."));
        let probe = exe_dir.join(".museek_write_test");
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return exe_dir;
        }
        let appdata = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
        let dir = appdata.join("Museek");
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
}

pub fn init_log() {
    let _ = std::fs::write(base_dir().join("museek_log.txt"), "");
}

pub fn log(msg: impl AsRef<str>) {
    let line = format!("{} {}\n", now_unix() % 86_400, msg.as_ref());
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(base_dir().join("museek_log.txt")) {
        let _ = f.write_all(line.as_bytes());
    }
}
