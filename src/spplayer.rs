//! Plays Spotify inside Museek using Spotify's official Web Playback SDK (Premium required).
//!
//! How it works: Museek runs a tiny web server on 127.0.0.1 and opens its page in your browser. The page loads Spotify's
//! SDK and becomes a Spotify Connect device called "Museek"; the browser (which has the DRM Spotify needs) plays the audio.
//! The page asks Museek for the access token and reports its status back. Museek then controls that device through the
//! normal Web API, exactly like any other Spotify device. Keep the tab open (minimised is fine).
//!
//! Spotify's terms: the SDK is for personal / non-commercial use unless Spotify approves otherwise.
use anyhow::Result;
use rand::{distributions::Alphanumeric, Rng};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct HostState {
    pub token: String,
    pub expires_at: i64,
    pub device_id: Option<String>,
    pub last_beat: Option<Instant>,
    pub error: Option<String>,
    pub ever_ready: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub enum HostStatus {
    Starting,
    Ready,
    Lost,
    Error(String),
}

pub struct SpHost {
    port: u16,
    key: String,
    state: Arc<Mutex<HostState>>,
}

impl SpHost {
    pub fn start() -> Result<SpHost> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let key: String = rand::thread_rng().sample_iter(&Alphanumeric).take(32).map(char::from).collect();
        let state = Arc::new(Mutex::new(HostState::default()));
        let (st, k) = (state.clone(), key.clone());
        std::thread::Builder::new().name("museek-spotify-host".into()).spawn(move || {
            for conn in listener.incoming() {
                if let Ok(stream) = conn {
                    let (st, k) = (st.clone(), k.clone());
                    std::thread::spawn(move || {
                        let _ = handle(stream, &st, &k, port);
                    });
                }
            }
        })?;
        Ok(SpHost { port, key, state })
    }

    /// The address to open in the browser (the key keeps other websites from reading your token).
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?k={}", self.port, self.key)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HostState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_token(&self, token: String, expires_at: i64) {
        let mut s = self.lock();
        s.token = token;
        s.expires_at = expires_at;
    }

    /// The device id, only while the page is alive (it sends a heartbeat every few seconds).
    pub fn device(&self) -> Option<String> {
        let s = self.lock();
        if s.last_beat.map_or(false, |t| t.elapsed() < Duration::from_secs(15)) { s.device_id.clone() } else { None }
    }

    pub fn status(&self) -> HostStatus {
        let s = self.lock();
        if let Some(e) = &s.error {
            return HostStatus::Error(e.clone());
        }
        let alive = s.last_beat.map_or(false, |t| t.elapsed() < Duration::from_secs(15));
        if alive && s.device_id.is_some() {
            HostStatus::Ready
        } else if s.ever_ready {
            HostStatus::Lost
        } else {
            HostStatus::Starting
        }
    }

    pub fn clear_error(&self) {
        self.lock().error = None;
    }
}

fn respond(stream: &mut TcpStream, code: u16, ctype: &str, body: &str) {
    let reason = match code {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn handle(mut stream: TcpStream, st: &Arc<Mutex<HostState>>, key: &str, port: u16) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
        if buf.len() > 16_384 {
            return Ok(());
        }
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let request = lines.next().unwrap_or("");
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let mut content_len = 0usize;
    let mut host_ok = false;
    for l in lines {
        let low = l.to_lowercase();
        if let Some(v) = low.strip_prefix("content-length:") {
            content_len = v.trim().parse().unwrap_or(0);
        }
        if let Some(v) = low.strip_prefix("host:") {
            let v = v.trim();
            host_ok = v == format!("127.0.0.1:{port}") || v == format!("localhost:{port}"); // blocks DNS-rebinding tricks
        }
    }
    if !host_ok {
        respond(&mut stream, 403, "text/plain", "forbidden");
        return Ok(());
    }
    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len.min(65_536) {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let want = format!("k={key}");
    let key_ok = query.split('&').any(|p| p == want);

    match (method, path) {
        ("GET", "/") => respond(&mut stream, 200, "text/html; charset=utf-8", PAGE),
        ("GET", "/token") if key_ok => {
            let s = st.lock().unwrap_or_else(|e| e.into_inner());
            if s.token.is_empty() {
                respond(&mut stream, 503, "application/json", "{\"error\":\"not signed in\"}");
            } else {
                respond(&mut stream, 200, "application/json", &json!({ "token": s.token, "expires_at": s.expires_at }).to_string());
            }
        }
        ("POST", "/event") if key_ok => {
            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            {
                let mut s = st.lock().unwrap_or_else(|e| e.into_inner());
                match v["type"].as_str() {
                    Some("ready") => {
                        s.device_id = v["device_id"].as_str().map(|d| d.to_string());
                        s.error = None;
                        s.ever_ready = true;
                        s.last_beat = Some(Instant::now());
                    }
                    Some("not_ready") => s.device_id = None,
                    Some("beat") => s.last_beat = Some(Instant::now()),
                    Some("error") => {
                        let msg = v["message"].as_str().unwrap_or("unknown error");
                        s.error = Some(match v["kind"].as_str() {
                            Some("account") => "Spotify Premium is required to play inside Museek.".to_string(),
                            Some("auth") => "Spotify needs you to sign in again (new permissions). Customize → Account.".to_string(),
                            Some("init") => "This browser can't play Spotify (it needs DRM support — use Edge or Chrome).".to_string(),
                            _ => format!("Player: {msg}"),
                        });
                    }
                    _ => {}
                }
            }
            respond(&mut stream, 200, "application/json", "{}");
        }
        _ => respond(&mut stream, 404, "text/plain", "not found"),
    }
    Ok(())
}

const PAGE: &str = r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Museek player</title>
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>
  html,body{height:100%;margin:0;background:#0F172A;color:#F8FAFC;font-family:Segoe UI,system-ui,sans-serif}
  .wrap{max-width:520px;margin:0 auto;padding:12vh 24px;text-align:center}
  h1{font-size:28px;margin:0 0 8px}
  p{color:#94A3B8;line-height:1.5}
  #status{margin:22px 0;padding:14px 18px;border-radius:14px;background:rgba(255,255,255,.07);font-size:15px}
  .ok{color:#34D399}.bad{color:#F87171}
  button{background:linear-gradient(135deg,#8B5CF6,#EC4899);color:#fff;border:0;border-radius:12px;padding:12px 22px;font-size:15px;font-weight:600;cursor:pointer}
</style></head><body><div class="wrap">
<h1>♫ Museek player</h1>
<p>This tab plays Spotify for the Museek overlay. Keep it open — you can minimise it.</p>
<div id="status">Starting…</div>
<button id="go">Click once to allow audio</button>
<p style="font-size:12px;margin-top:36px">Needs Spotify Premium. Closing this tab stops the music.</p>
</div>
<script>
const K = new URLSearchParams(location.search).get('k') || '';
const $s = document.getElementById('status');
function ui(t, cls){ $s.textContent = t; $s.className = cls || ''; }
function send(o){ return fetch('/event?k=' + encodeURIComponent(K), {method:'POST', body: JSON.stringify(o)}); }
async function getToken(){
  const r = await fetch('/token?k=' + encodeURIComponent(K));
  if (!r.ok) throw new Error('Museek has no token yet');
  return (await r.json()).token;
}
let player = null, fails = 0;
window.onSpotifyWebPlaybackSDKReady = () => {
  player = new Spotify.Player({
    name: 'Museek',
    getOAuthToken: cb => { getToken().then(cb).catch(() => ui('Waiting for Museek…', 'bad')); },
    volume: 0.8
  });
  player.addListener('ready', ({device_id}) => { ui('Ready — Museek can play from this tab ✓', 'ok'); send({type:'ready', device_id}); });
  player.addListener('not_ready', () => { ui('Player went offline…', 'bad'); send({type:'not_ready'}); });
  player.addListener('initialization_error', ({message}) => { ui('This browser can\'t play Spotify: ' + message, 'bad'); send({type:'error', kind:'init', message}); });
  player.addListener('authentication_error', ({message}) => { ui('Sign in again in Museek (new permissions needed).', 'bad'); send({type:'error', kind:'auth', message}); });
  player.addListener('account_error', ({message}) => { ui('Spotify Premium is required.', 'bad'); send({type:'error', kind:'account', message}); });
  player.addListener('playback_error', ({message}) => { send({type:'error', kind:'playback', message}); });
  player.addListener('autoplay_failed', () => ui('Click the button so the browser allows audio.', 'bad'));
  player.connect().then(ok => { if (!ok) ui('Could not connect to Spotify.', 'bad'); });
};
document.getElementById('go').addEventListener('click', () => { if (player) player.activateElement(); ui('Audio allowed ✓', 'ok'); });
document.body.addEventListener('click', () => { if (player) player.activateElement(); }, {once:true});
setInterval(() => {
  send({type:'beat'}).then(() => { fails = 0; }).catch(() => {
    if (++fails >= 4) { if (player) player.disconnect(); ui('Museek was closed. You can close this tab.', 'bad'); }
  });
}, 4000);
const s = document.createElement('script'); s.src = 'https://sdk.scdn.co/spotify-player.js'; s.async = true; document.head.appendChild(s);
</script></body></html>"##;
