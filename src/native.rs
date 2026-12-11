//! Optional, UNOFFICIAL native Spotify player built on the open-source `librespot` library.
//!
//! It plays Spotify audio straight inside Museek — no browser engine, nothing else open. It works by signing in to Spotify
//! the way Spotify's own apps do and decoding the audio itself, which Spotify's terms of service do not allow for third-party
//! apps. Spotify may limit or suspend accounts that use such clients. It is therefore OFF unless you turn it on yourself
//! (welcome screen or Settings) and accept the warning; it is meant for personal listening on your own Premium account.
//!
//! Compiled only with the `native-spotify` feature. Without it, `AVAILABLE` is false and the option isn't offered.
use crate::hub::Cmd;
use std::sync::mpsc::Sender;

pub const AVAILABLE: bool = cfg!(feature = "native-spotify");

pub const WARNING: &str = "The native player is unofficial. It signs in to Spotify the way Spotify's own apps do and decodes the audio itself, \
which Spotify's terms don't allow for third-party apps. Spotify could limit or suspend your account for it.\n\n\
Use it only for personal listening on your own Premium account, and only if you accept that risk. Museek never records or saves the audio.";

/// What the engine reports back to the hub.
#[derive(Debug, Clone)]
pub enum NativeEvent {
    LoggedIn,
    LoginFailed(String),
    Playing(u32),
    Paused(u32),
    Ended,
    Unavailable,
    Stopped,
}

pub enum NCmd {
    Login,
    Load { base62: String, pos_ms: u32 },
    Play,
    Pause,
    Seek(u32),
    Volume(f32),
    Stop,
}

#[cfg(feature = "native-spotify")]
mod real {
    use super::{NCmd, NativeEvent};
    use crate::hub::Cmd;
    use crate::util;
    use librespot::core::{authentication::Credentials, cache::Cache, config::SessionConfig, session::Session, spotify_id::SpotifyId, SpotifyUri};
    use librespot::playback::{
        audio_backend,
        config::{AudioFormat, PlayerConfig},
        mixer::{self, Mixer, MixerConfig},
        player::{Player, PlayerEvent},
    };
    use std::sync::mpsc::Sender;
    use std::sync::Arc;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

    pub struct Native {
        tx: UnboundedSender<NCmd>,
    }

    impl Native {
        pub fn start(hub: Sender<Cmd>) -> anyhow::Result<Native> {
            let (tx, rx) = unbounded_channel::<NCmd>();
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
            std::thread::Builder::new().name("museek-native-spotify".into()).spawn(move || {
                rt.block_on(run(rx, hub));
            })?;
            Ok(Native { tx })
        }

        pub fn send(&self, cmd: NCmd) {
            let _ = self.tx.send(cmd);
        }
    }

    struct Engine {
        _session: Session,
        player: Arc<Player>,
        mixer: Arc<dyn Mixer>,
    }

    async fn run(mut rx: UnboundedReceiver<NCmd>, hub: Sender<Cmd>) {
        let mut engine: Option<Engine> = None;
        while let Some(cmd) = rx.recv().await {
            match cmd {
                NCmd::Login => {
                    if engine.is_some() {
                        let _ = hub.send(Cmd::NativeEvent(NativeEvent::LoggedIn));
                        continue;
                    }
                    match connect(&hub).await {
                        Ok(e) => {
                            engine = Some(e);
                            let _ = hub.send(Cmd::NativeEvent(NativeEvent::LoggedIn));
                        }
                        Err(msg) => {
                            util::log(format!("native Spotify login failed: {msg}"));
                            let _ = hub.send(Cmd::NativeEvent(NativeEvent::LoginFailed(msg)));
                        }
                    }
                }
                NCmd::Load { base62, pos_ms } => {
                    if let Some(e) = &engine {
                        match SpotifyId::from_base62(&base62) {
                            Ok(id) => e.player.load(SpotifyUri::Track { id }, true, pos_ms),
                            Err(_) => {
                                let _ = hub.send(Cmd::NativeEvent(NativeEvent::Unavailable));
                            }
                        }
                    }
                }
                NCmd::Play => {
                    if let Some(e) = &engine {
                        e.player.play();
                    }
                }
                NCmd::Pause => {
                    if let Some(e) = &engine {
                        e.player.pause();
                    }
                }
                NCmd::Seek(ms) => {
                    if let Some(e) = &engine {
                        e.player.seek(ms);
                    }
                }
                NCmd::Volume(v) => {
                    if let Some(e) = &engine {
                        e.mixer.set_volume((v.clamp(0.0, 1.0) * 65535.0) as u16);
                    }
                }
                NCmd::Stop => {
                    if let Some(e) = &engine {
                        e.player.stop();
                    }
                }
            }
        }
    }

    /// Signs in (a browser window opens the first time; afterwards the saved login is reused) and starts the audio player.
    async fn connect(hub: &Sender<Cmd>) -> Result<Engine, String> {
        let session_config = SessionConfig::default();
        let dir = util::base_dir().join("spotify-native");
        let cache = Cache::new(Some(dir.clone()), Some(dir.clone()), None::<std::path::PathBuf>, None).map_err(|e| e.to_string())?;
        let credentials = match cache.credentials() {
            Some(c) => c,
            None => {
                let client_id = session_config.client_id.clone();
                let token = tokio::task::spawn_blocking(move || {
                    librespot::oauth::OAuthClientBuilder::new(&client_id, "http://127.0.0.1:8898/login", vec!["streaming"])
                        .open_in_browser()
                        .build()
                        .map_err(|e| format!("{e:?}"))?
                        .get_access_token()
                        .map_err(|e| format!("{e:?}"))
                })
                .await
                .map_err(|e| e.to_string())??;
                Credentials::with_access_token(token.access_token)
            }
        };
        let session = Session::new(session_config, Some(cache));
        session.connect(credentials, true).await.map_err(|e| e.to_string())?;

        let backend = audio_backend::find(None).ok_or_else(|| "no audio output available".to_string())?;
        let mixer_builder = mixer::find(None).ok_or_else(|| "no mixer available".to_string())?;
        let mixer = mixer_builder(MixerConfig::default()).map_err(|e| e.to_string())?;
        let player = Player::new(PlayerConfig::default(), session.clone(), mixer.get_soft_volume(), move || backend(None, AudioFormat::default()));

        let mut channel = player.get_player_event_channel();
        let hub2 = hub.clone();
        tokio::spawn(async move {
            while let Some(event) = channel.recv().await {
                let mapped = match event {
                    PlayerEvent::Playing { position_ms, .. } => Some(NativeEvent::Playing(position_ms)),
                    PlayerEvent::Paused { position_ms, .. } => Some(NativeEvent::Paused(position_ms)),
                    PlayerEvent::EndOfTrack { .. } => Some(NativeEvent::Ended),
                    PlayerEvent::Unavailable { .. } => Some(NativeEvent::Unavailable),
                    PlayerEvent::Stopped { .. } => Some(NativeEvent::Stopped),
                    _ => None,
                };
                if let Some(m) = mapped {
                    let _ = hub2.send(Cmd::NativeEvent(m));
                }
            }
        });
        Ok(Engine { _session: session, player, mixer })
    }
}

#[cfg(feature = "native-spotify")]
pub use real::Native;

#[cfg(not(feature = "native-spotify"))]
pub struct Native;

#[cfg(not(feature = "native-spotify"))]
impl Native {
    pub fn start(_hub: Sender<Cmd>) -> anyhow::Result<Native> {
        Err(anyhow::anyhow!("this build was made without the native player (build with --features native-spotify)"))
    }
    pub fn send(&self, _cmd: NCmd) {}
}
