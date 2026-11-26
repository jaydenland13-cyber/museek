//! Synced lyrics from lrclib.net (free, no key).
use serde_json::Value;

pub fn parse_lrc(text: &str) -> Vec<(f64, String)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let stamp = &stripped[..end];
            let Some((m, s)) = stamp.split_once(':') else { break };
            let (Ok(m), Ok(s)) = (m.parse::<f64>(), s.parse::<f64>()) else { break };
            stamps.push(m * 60.0 + s);
            rest = stripped[end + 1..].trim_start();
        }
        for t in stamps {
            out.push((t, rest.trim().to_string()));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    out
}

pub fn fetch(agent: &ureq::Agent, title: &str, artist: &str, duration_ms: u64) -> Option<Vec<(f64, String)>> {
    // 1) exact lookup (needs the duration)
    if duration_ms > 0 {
        let secs = (duration_ms as f64 / 1000.0).round() as u64;
        if let Ok(resp) = agent
            .get("https://lrclib.net/api/get")
            .query("track_name", title)
            .query("artist_name", artist)
            .query("duration", &secs.to_string())
            .call()
        {
            if let Ok(v) = resp.into_json::<Value>() {
                if let Some(text) = v.get("syncedLyrics").and_then(|x| x.as_str()) {
                    let lines = parse_lrc(text);
                    if !lines.is_empty() {
                        return Some(lines);
                    }
                }
            }
        }
    }
    // 2) search fallback
    let resp = agent.get("https://lrclib.net/api/search").query("track_name", title).query("artist_name", artist).call().ok()?;
    let v: Value = resp.into_json().ok()?;
    let want = duration_ms as f64 / 1000.0;
    let mut best: Option<(f64, &str)> = None;
    for item in v.as_array()? {
        let Some(text) = item.get("syncedLyrics").and_then(|x| x.as_str()) else { continue };
        if text.trim().is_empty() {
            continue;
        }
        let diff = if duration_ms > 0 { (item.get("duration").and_then(|d| d.as_f64()).unwrap_or(want) - want).abs() } else { 0.0 };
        if best.map_or(true, |(d, _)| diff < d) {
            best = Some((diff, text));
        }
    }
    let lines = parse_lrc(best?.1);
    if lines.is_empty() { None } else { Some(lines) }
}
