//! "Copy diagnostics": one block of text with the version, settings (secrets removed) and the latest log lines, to paste when
//! asking for help.
use crate::settings::Settings;
use crate::{updater, util};

fn mask(s: &str) -> String {
    if s.is_empty() {
        "(none)".into()
    } else {
        let head: String = s.chars().take(4).collect();
        format!("{head}… (hidden)")
    }
}

pub fn report(s: &Settings) -> String {
    let mut c = s.clone();
    c.gemini_api_key_protected = if c.gemini_api_key_protected.is_empty() { "(none)".into() } else { "(set, hidden)".into() };
    c.spotify_client_id = mask(&c.spotify_client_id);
    c.discord_app_id = mask(&c.discord_app_id);
    c.extra.clear();

    let mut out = format!(
        "Museek {} diagnostics\nOS: {} / {}\nSource: {}   Spotify engine: {}   Native build: {}\n",
        updater::current_version(),
        std::env::consts::OS,
        std::env::consts::ARCH,
        s.music_source,
        s.spotify_engine_kind(),
        crate::native::AVAILABLE
    );
    out.push_str("\nSettings (secrets hidden):\n");
    out.push_str(&serde_json::to_string_pretty(&c).unwrap_or_default());

    let log = std::fs::read_to_string(util::base_dir().join("museek_log.txt")).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    let start = lines.len().saturating_sub(40);
    out.push_str("\n\nLog (last lines):\n");
    out.push_str(&lines[start..].join("\n"));

    if let Ok(crash) = std::fs::read_to_string(util::base_dir().join("crash_log.txt")) {
        if !crash.trim().is_empty() {
            out.push_str("\n\nLast crash:\n");
            out.push_str(&crash.chars().take(1500).collect::<String>());
        }
    }
    out
}
