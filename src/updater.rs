//! In-app updater: GitHub "latest release" (or a small JSON manifest) → download → verify → swap the exe → restart.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

/// Set this to e.g. "https://api.github.com/repos/YOURNAME/Museek/releases/latest" before you publish.
pub const DEFAULT_UPDATE_URL: &str = "https://api.github.com/repos/jaydenland13-cyber/museek-releases/releases/latest";

#[derive(Clone, Debug)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: Option<String>,
    pub notes: String,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parts(v: &str) -> Vec<u64> {
    v.trim().split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let (a, b) = (parts(latest), parts(current));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Ok(Some) = a newer version exists, Ok(None) = up to date, Err = a message for the user.
pub fn check(agent: &ureq::Agent, url: &str) -> Result<Option<UpdateInfo>, String> {
    if url.is_empty() {
        return Err("This build has no update source configured.".into());
    }
    if !url.starts_with("https://") {
        return Err("The update URL must be https.".into());
    }
    let v: Value = agent.get(url).set("User-Agent", "Museek-Updater").call().map_err(|e| format!("Couldn't check for updates: {e}"))?.into_json().map_err(|e| e.to_string())?;

    let (version, download, sha, notes);
    if let Some(tag) = v["tag_name"].as_str() {
        version = tag.trim_start_matches(['v', 'V']).to_string();
        notes = v["body"].as_str().unwrap_or("").to_string();
        let assets = v["assets"].as_array().cloned().unwrap_or_default();
        let exe = assets
            .iter()
            .find(|a| a["name"].as_str().map_or(false, |n| n.eq_ignore_ascii_case("museek.exe")))
            .or_else(|| assets.iter().find(|a| a["name"].as_str().map_or(false, |n| n.to_lowercase().ends_with(".exe"))));
        let Some(exe) = exe else { return Err("The latest release has no .exe attached.".into()) };
        download = exe["browser_download_url"].as_str().unwrap_or("").to_string();
        sha = exe["digest"].as_str().map(|d| d.trim_start_matches("sha256:").to_string());
    } else {
        version = v["version"].as_str().unwrap_or("").trim_start_matches(['v', 'V']).to_string();
        download = v["url"].as_str().unwrap_or("").to_string();
        sha = v["sha256"].as_str().map(|s| s.to_string());
        notes = v["notes"].as_str().unwrap_or("").to_string();
    }
    if !is_newer(&version, current_version()) {
        return Ok(None);
    }
    if !download.starts_with("https://") {
        return Err("The download link must be https.".into());
    }
    let notes: String = notes.chars().take(600).collect();
    Ok(Some(UpdateInfo { version, url: download, sha256: sha.filter(|s| !s.is_empty()), notes }))
}

/// Downloads, verifies and swaps in the new exe, then starts it. The caller should quit when this returns Ok.
pub fn install(agent: &ureq::Agent, info: &UpdateInfo, progress: &dyn Fn(u32)) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("no exe folder")?.to_path_buf();
    let tmp = dir.join("Museek.update.tmp");
    let old = dir.join(format!("{}.old", exe.file_name().and_then(|n| n.to_str()).unwrap_or("Museek.exe")));

    let resp = agent.get(&info.url).set("User-Agent", "Museek-Updater").call().map_err(|e| format!("Download failed: {e}"))?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("Museek can't write to its own folder ({e}). Download the new version manually."))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let (mut done, mut last, mut first) = (0u64, 101u32, true);
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download failed: {e}"))?;
        if n == 0 {
            break;
        }
        if first {
            first = false;
            if n < 2 || &buf[..2] != b"MZ" {
                let _ = std::fs::remove_file(&tmp);
                return Err("The downloaded file doesn't look like Museek.exe — update cancelled.".into());
            }
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hasher.update(&buf[..n]);
        done += n as u64;
        if total > 0 {
            let pct = (done * 100 / total) as u32;
            if pct != last {
                last = pct;
                progress(pct);
            }
        }
    }
    drop(file);
    if done < 1_000_000 {
        let _ = std::fs::remove_file(&tmp);
        return Err("The downloaded file is too small — update cancelled.".into());
    }
    if let Some(want) = &info.sha256 {
        let got = format!("{:x}", hasher.finalize());
        if !got.eq_ignore_ascii_case(want) {
            let _ = std::fs::remove_file(&tmp);
            return Err("The download failed its integrity check (SHA-256) — update cancelled.".into());
        }
    }

    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Couldn't replace the running exe: {e}"))?; // a running exe can be renamed, not overwritten
    if let Err(e) = std::fs::rename(&tmp, &exe) {
        let _ = std::fs::rename(&old, &exe); // roll back
        return Err(format!("Couldn't install the update: {e}"));
    }
    std::process::Command::new(&exe).arg("--wait-pid").arg(std::process::id().to_string()).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(name) = exe.file_name().and_then(|n| n.to_str()) {
            let _ = std::fs::remove_file(exe.with_file_name(format!("{name}.old")));
        }
    }
}
