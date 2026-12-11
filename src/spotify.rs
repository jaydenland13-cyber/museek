//! Spotify Web API over plain blocking HTTP. Sign-in uses PKCE (no client secret) with a one-shot local callback server.
use crate::model::{LocalTrack, QueueItem, SpPlaylist, Track};
use crate::util;
use anyhow::{anyhow, bail, Result};
use base64::Engine;
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const REDIRECT: &str = "http://127.0.0.1:8888/callback";
const SCOPES: &str = "user-read-currently-playing user-read-playback-state user-modify-playback-state user-read-recently-played user-library-read user-library-modify streaming user-read-email user-read-private playlist-read-private playlist-read-collaborative";

/// Also reads the token cache written by the C# build (PascalCase keys), so existing logins keep working.
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Token {
    #[serde(default, alias = "AccessToken")]
    pub access_token: String,
    #[serde(default, alias = "RefreshToken")]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default, alias = "Scope")]
    pub scope: String,
}

fn cache_path() -> std::path::PathBuf {
    util::base_dir().join(".spotify_cache")
}

fn token_from_json(v: &Value, old_refresh: &str) -> Result<Token> {
    let access = v["access_token"].as_str().ok_or_else(|| anyhow!("no access token in reply"))?.to_string();
    let refresh = v["refresh_token"].as_str().map(|s| s.to_string()).unwrap_or_else(|| old_refresh.to_string());
    let expires_in = v["expires_in"].as_i64().unwrap_or(3600);
    Ok(Token { access_token: access, refresh_token: refresh, expires_at: util::now_unix() + expires_in, scope: v["scope"].as_str().unwrap_or("").to_string() })
}

pub struct Spotify {
    agent: ureq::Agent,
    token: Option<Token>,
    pub client_id: String,
    pub user_name: Option<String>,
}

impl Spotify {
    pub fn new(agent: ureq::Agent) -> Self {
        Self { agent, token: None, client_id: String::new(), user_name: None }
    }

    /// Reuse a saved login (never opens the browser).
    pub fn load_cached(&mut self) -> bool {
        let Ok(text) = std::fs::read_to_string(cache_path()) else { return false };
        match serde_json::from_str::<Token>(&text) {
            Ok(t) if !t.refresh_token.is_empty() => {
                self.token = Some(t);
                true
            }
            _ => false,
        }
    }

    pub fn is_signed_in(&self) -> bool {
        self.token.is_some()
    }

    /// Logins made before in-app playback existed lack the "streaming" permission: one new sign-in fixes that.
    pub fn has_streaming_scope(&self) -> bool {
        self.token.as_ref().map_or(false, |t| t.scope.split_whitespace().any(|s| s == "streaming"))
    }

    /// A token with at least `min_secs` of life left (refreshed if needed) — handed to the in-app player page.
    pub fn fresh_token(&mut self, min_secs: i64) -> Option<(String, i64)> {
        let near = self.token.as_ref().map_or(true, |t| t.access_token.is_empty() || t.expires_at - util::now_unix() < min_secs);
        if near {
            let _ = self.refresh();
        }
        self.token.as_ref().map(|t| (t.access_token.clone(), t.expires_at))
    }

    pub fn set_token(&mut self, t: Token) {
        if let Ok(j) = serde_json::to_string(&t) {
            let _ = std::fs::write(cache_path(), j);
        }
        self.token = Some(t);
    }

    pub fn sign_out(&mut self) {
        self.token = None;
        self.user_name = None;
        let _ = std::fs::remove_file(cache_path());
        util::log("signed out of Spotify");
    }

    fn access_token(&mut self) -> Result<String> {
        let t = self.token.as_ref().ok_or_else(|| anyhow!("not signed in"))?;
        if !t.access_token.is_empty() && t.expires_at - util::now_unix() > 60 {
            return Ok(t.access_token.clone());
        }
        self.refresh()?;
        Ok(self.token.as_ref().map(|t| t.access_token.clone()).unwrap_or_default())
    }

    fn refresh(&mut self) -> Result<()> {
        let rt = self.token.as_ref().map(|t| t.refresh_token.clone()).unwrap_or_default();
        if rt.is_empty() {
            bail!("no saved Spotify login");
        }
        let cid = self.client_id.clone();
        let res = self.agent.post("https://accounts.spotify.com/api/token").send_form(&[("grant_type", "refresh_token"), ("refresh_token", &rt), ("client_id", &cid)]);
        match res {
            Ok(r) => {
                let v: Value = r.into_json()?;
                let t = token_from_json(&v, &rt)?;
                self.set_token(t);
                Ok(())
            }
            Err(ureq::Error::Status(code, _)) if code == 400 || code == 401 => {
                self.sign_out();
                bail!("Spotify login expired — sign in again")
            }
            Err(e) => Err(e.into()),
        }
    }

    /// One API call; refreshes the token once on 401. `Ok(None)` = empty reply (204).
    fn call(&mut self, method: &str, path: &str, query: &[(&str, &str)], body: Option<Value>) -> Result<Option<Value>> {
        for attempt in 0..2 {
            let tok = self.access_token()?;
            let mut req = self.agent.request(method, &format!("https://api.spotify.com{path}")).set("Authorization", &format!("Bearer {tok}"));
            for (k, v) in query {
                req = req.query(k, v);
            }
            let res = match (&body, method) {
                (Some(b), _) => req.send_json(b.clone()),
                (None, "GET") | (None, "DELETE") => req.call(),
                (None, _) => req.send_string(""),
            };
            match res {
                Ok(r) => {
                    if r.status() == 204 {
                        return Ok(None);
                    }
                    let text = r.into_string()?;
                    if text.trim().is_empty() {
                        return Ok(None);
                    }
                    return Ok(Some(serde_json::from_str(&text)?));
                }
                Err(ureq::Error::Status(401, _)) if attempt == 0 => {
                    if let Some(t) = self.token.as_mut() {
                        t.expires_at = 0; // force a refresh
                    }
                }
                Err(ureq::Error::Status(code, r)) => {
                    let msg = r.into_string().unwrap_or_default();
                    bail!("Spotify {code}: {}", msg.chars().take(160).collect::<String>());
                }
                Err(e) => return Err(e.into()),
            }
        }
        bail!("Spotify rejected the login")
    }

    pub fn load_user(&mut self) {
        if let Ok(Some(v)) = self.call("GET", "/v1/me", &[], None) {
            let name = v["display_name"].as_str().filter(|s| !s.is_empty()).or_else(|| v["id"].as_str());
            self.user_name = name.map(|s| s.to_string());
        }
    }

    // ------------------------------------------------------------------------ reads ----
    pub fn current(&mut self) -> Result<Option<Track>> {
        let Some(v) = self.call("GET", "/v1/me/player", &[("additional_types", "track")], None)? else { return Ok(None) };
        let item = &v["item"];
        if item.is_null() || item["type"].as_str() != Some("track") {
            return Ok(None);
        }
        let artists: Vec<&str> = item["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
        Ok(Some(Track {
            id: item["id"].as_str().unwrap_or("").to_string(),
            title: item["name"].as_str().unwrap_or("").to_string(),
            artist: artists.join(", "),
            album: item["album"]["name"].as_str().unwrap_or("").to_string(),
            duration_ms: item["duration_ms"].as_u64().unwrap_or(0),
            progress_ms: v["progress_ms"].as_u64().unwrap_or(0),
            playing: v["is_playing"].as_bool().unwrap_or(false),
            art_url: item["album"]["images"][0]["url"].as_str().map(|s| s.to_string()),
            shuffle: v["shuffle_state"].as_bool().unwrap_or(false),
            repeat: v["repeat_state"].as_str().unwrap_or("off").to_string(),
            volume: v["device"]["volume_percent"].as_u64().map(|x| x as u32),
        }))
    }

    pub fn queue(&mut self) -> Result<Vec<QueueItem>> {
        let Some(v) = self.call("GET", "/v1/me/player/queue", &[], None)? else { return Ok(Vec::new()) };
        Ok(v["queue"]
            .as_array()
            .map(|a| {
                a.iter()
                    .take(8)
                    .map(|i| QueueItem {
                        title: i["name"].as_str().unwrap_or("").to_string(),
                        artist: i["artists"].as_array().map(|ar| ar.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                        duration_ms: i["duration_ms"].as_u64().unwrap_or(0),
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    // --------------------------------------------------------------------- controls ----
    pub fn pause(&mut self) -> Result<()> {
        self.call("PUT", "/v1/me/player/pause", &[], None).map(|_| ())
    }
    pub fn resume(&mut self) -> Result<()> {
        self.call("PUT", "/v1/me/player/play", &[], None).map(|_| ())
    }
    pub fn next(&mut self) -> Result<()> {
        self.call("POST", "/v1/me/player/next", &[], None).map(|_| ())
    }
    pub fn previous(&mut self) -> Result<()> {
        self.call("POST", "/v1/me/player/previous", &[], None).map(|_| ())
    }
    pub fn seek(&mut self, ms: u64) -> Result<()> {
        self.call("PUT", "/v1/me/player/seek", &[("position_ms", &ms.to_string())], None).map(|_| ())
    }
    pub fn set_volume(&mut self, percent: u32) -> Result<()> {
        self.call("PUT", "/v1/me/player/volume", &[("volume_percent", &percent.min(100).to_string())], None).map(|_| ())
    }
    pub fn set_shuffle(&mut self, on: bool) -> Result<()> {
        self.call("PUT", "/v1/me/player/shuffle", &[("state", if on { "true" } else { "false" })], None).map(|_| ())
    }
    pub fn set_repeat(&mut self, mode: &str) -> Result<()> {
        self.call("PUT", "/v1/me/player/repeat", &[("state", mode)], None).map(|_| ())
    }

    /// First search hit as (uri, "Title — Artist").
    fn search_first(&mut self, query: &str) -> Result<Option<(String, String)>> {
        let Some(v) = self.call("GET", "/v1/search", &[("q", query), ("type", "track"), ("limit", "1")], None)? else { return Ok(None) };
        let t = &v["tracks"]["items"][0];
        let Some(uri) = t["uri"].as_str() else { return Ok(None) };
        let artists: Vec<&str> = t["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
        Ok(Some((uri.to_string(), format!("{} — {}", t["name"].as_str().unwrap_or(""), artists.join(", ")))))
    }

    pub fn search_and_play(&mut self, query: &str) -> Result<Option<String>> {
        let Some((uri, label)) = self.search_first(query)? else { return Ok(None) };
        self.call("PUT", "/v1/me/player/play", &[], Some(json!({ "uris": [uri] })))?;
        Ok(Some(label))
    }

    pub fn add_to_queue(&mut self, query: &str) -> Result<Option<String>> {
        let Some((uri, label)) = self.search_first(query)? else { return Ok(None) };
        self.call("POST", "/v1/me/player/queue", &[("uri", &uri)], None)?;
        Ok(Some(label))
    }

    // -------------------------------------------------------------- browse & start playback ----
    pub fn search_tracks(&mut self, query: &str) -> Result<Vec<LocalTrack>> {
        let Some(v) = self.call("GET", "/v1/search", &[("q", query), ("type", "track"), ("limit", "20")], None)? else { return Ok(Vec::new()) };
        Ok(v["tracks"]["items"].as_array().map(|a| a.iter().filter_map(track_item).collect()).unwrap_or_default())
    }

    pub fn liked_tracks(&mut self) -> Result<Vec<LocalTrack>> {
        let Some(v) = self.call("GET", "/v1/me/tracks", &[("limit", "50")], None)? else { return Ok(Vec::new()) };
        Ok(v["items"].as_array().map(|a| a.iter().filter_map(|i| track_item(&i["track"])).collect()).unwrap_or_default())
    }

    pub fn playlists(&mut self) -> Result<Vec<SpPlaylist>> {
        let Some(v) = self.call("GET", "/v1/me/playlists", &[("limit", "50")], None)? else { return Ok(Vec::new()) };
        Ok(v["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        Some(SpPlaylist {
                            id: p["id"].as_str()?.to_string(),
                            name: p["name"].as_str().unwrap_or("Playlist").to_string(),
                            uri: p["uri"].as_str()?.to_string(),
                            total: p["tracks"]["total"].as_u64().or_else(|| p["items"]["total"].as_u64()).unwrap_or(0),
                            owner: p["owner"]["display_name"].as_str().unwrap_or("").to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    pub fn playlist_tracks(&mut self, id: &str) -> Result<Vec<LocalTrack>> {
        let Some(v) = self.call("GET", &format!("/v1/playlists/{id}/tracks"), &[("limit", "50")], None)? else { return Ok(Vec::new()) };
        Ok(v["items"].as_array().map(|a| a.iter().filter_map(|i| track_item(&i["track"])).collect()).unwrap_or_default())
    }

    /// Start playback: `uris` (a list to play from the first), or a `context` (playlist / album) optionally from `offset`.
    /// With a `device` (Museek's in-app player) the playback moves there.
    pub fn play(&mut self, device: Option<&str>, uris: Vec<String>, context: Option<&str>, offset: Option<&str>) -> Result<()> {
        let mut body = serde_json::Map::new();
        if !uris.is_empty() {
            body.insert("uris".into(), json!(uris));
        }
        if let Some(c) = context {
            body.insert("context_uri".into(), json!(c));
        }
        if let Some(o) = offset {
            body.insert("offset".into(), json!({ "uri": o }));
        }
        let query: Vec<(&str, &str)> = match device {
            Some(d) => vec![("device_id", d)],
            None => Vec::new(),
        };
        self.call("PUT", "/v1/me/player/play", &query, Some(Value::Object(body))).map(|_| ())
    }

    // ------------------------------------------------------------------------ likes ----
    pub fn is_saved(&mut self, id: &str) -> bool {
        matches!(self.call("GET", "/v1/me/tracks/contains", &[("ids", id)], None), Ok(Some(v)) if v[0].as_bool() == Some(true))
    }
    pub fn set_saved(&mut self, id: &str, saved: bool) -> Result<()> {
        self.call(if saved { "PUT" } else { "DELETE" }, "/v1/me/tracks", &[("ids", id)], None).map(|_| ())
    }
}

fn track_item(t: &Value) -> Option<LocalTrack> {
    let uri = t["uri"].as_str()?;
    if t["type"].as_str().map_or(false, |x| x != "track") {
        return None;
    }
    let artists: Vec<&str> = t["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
    Some(LocalTrack {
        id: uri.to_string(),
        title: t["name"].as_str().unwrap_or("").to_string(),
        artist: artists.join(", "),
        album: t["album"]["name"].as_str().unwrap_or("").to_string(),
        duration_ms: t["duration_ms"].as_u64().unwrap_or(0),
        path: None,
        stream_id: None,
        art_url: t["album"]["images"][1]["url"].as_str().or_else(|| t["album"]["images"][0]["url"].as_str()).map(|s| s.to_string()),
    })
}

fn random_string(n: usize) -> String {
    rand::thread_rng().sample_iter(&Alphanumeric).take(n).map(char::from).collect()
}

fn respond(stream: &mut std::net::TcpStream, ok: bool) {
    let body = if ok {
        "<html><body style='font-family:Segoe UI,sans-serif;background:#0F172A;color:#fff;text-align:center;padding-top:15vh'><h1>Museek is connected</h1><p>You can close this tab and go back to Museek.</p></body></html>"
    } else {
        "<html><body style='font-family:Segoe UI,sans-serif;text-align:center;padding-top:15vh'><h1>Sign-in didn't complete</h1></body></html>"
    };
    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
}

/// Full PKCE sign-in: opens the browser and waits (up to 3 min) for Spotify to call back. Runs on its own thread.
pub fn sign_in(agent: &ureq::Agent, client_id: &str, cancel: Arc<AtomicBool>) -> Result<Token> {
    let verifier = random_string(96);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random_string(16);

    let listener = TcpListener::bind("127.0.0.1:8888").map_err(|e| anyhow!("port 8888 is busy ({e})"))?;
    listener.set_nonblocking(true)?;

    let url = format!(
        "https://accounts.spotify.com/authorize?client_id={}&response_type=code&redirect_uri={}&scope={}&code_challenge_method=S256&code_challenge={}&state={}",
        util::urlenc(client_id),
        util::urlenc(REDIRECT),
        util::urlenc(SCOPES),
        challenge,
        state
    );
    webbrowser::open(&url).map_err(|e| anyhow!("couldn't open the browser: {e}"))?;

    let deadline = Instant::now() + Duration::from_secs(180);
    let code = loop {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        if Instant::now() > deadline {
            bail!("timed out waiting for the browser");
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let target = req.lines().next().unwrap_or("").split_whitespace().nth(1).unwrap_or("");
                let query = target.split_once('?').map(|x| x.1).unwrap_or("");
                let (mut code, mut err, mut got_state) = (None, None, None);
                for pair in query.split('&') {
                    if let Some((k, v)) = pair.split_once('=') {
                        match k {
                            "code" => code = Some(v.to_string()),
                            "error" => err = Some(v.to_string()),
                            "state" => got_state = Some(v.to_string()),
                            _ => {}
                        }
                    }
                }
                if code.is_none() && err.is_none() {
                    respond(&mut stream, false); // e.g. a favicon request: keep waiting
                    continue;
                }
                respond(&mut stream, err.is_none());
                if let Some(e) = err {
                    bail!("Spotify said: {e}");
                }
                if got_state.as_deref() != Some(state.as_str()) {
                    bail!("the sign-in response didn't match (try again)");
                }
                break code.unwrap_or_default();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
            Err(e) => bail!("{e}"),
        }
    };

    let res = agent
        .post("https://accounts.spotify.com/api/token")
        .send_form(&[("client_id", client_id), ("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", REDIRECT), ("code_verifier", &verifier)]);
    match res {
        Ok(r) => token_from_json(&r.into_json::<Value>()?, ""),
        Err(ureq::Error::Status(c, r)) => bail!("Spotify refused the code ({c}): {}", r.into_string().unwrap_or_default().chars().take(120).collect::<String>()),
        Err(e) => Err(e.into()),
    }
}
