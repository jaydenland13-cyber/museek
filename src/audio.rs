//! The audio engine: one thread owns the sound device and the current track. Commands come in over a channel; while a track
//! is playing it wakes 4× a second to update the position and to notice when the song has ended. While paused or idle it
//! sleeps completely (zero CPU).
use crate::hub::Cmd;
use crate::util;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub enum AudioInput {
    File(PathBuf),
    Bytes(Arc<Vec<u8>>),
}

pub enum AudioCmd {
    Load { input: AudioInput, gen: u64 },
    Pause,
    Resume,
    Stop,
    Seek(u64),
    Volume(f32),
}

#[derive(Default)]
pub struct AudioState {
    pub position_ms: AtomicU64,
    pub duration_ms: AtomicU64, // 0 = unknown
    pub playing: AtomicBool,
    pub loaded: AtomicBool,
    pub no_device: AtomicBool,
}

struct SharedBytes(Arc<Vec<u8>>);
impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn make_sink(handle: &OutputStreamHandle, input: &AudioInput, volume: f32, skip_ms: u64) -> Result<(Sink, u64), String> {
    let sink = Sink::try_new(handle).map_err(|e| format!("audio device: {e}"))?;
    sink.set_volume(volume);
    let skip = Duration::from_millis(skip_ms);
    let duration_ms;
    match input {
        AudioInput::File(path) => {
            let file = File::open(path).map_err(|e| format!("can't open the file: {e}"))?;
            let dec = Decoder::new(BufReader::new(file)).map_err(|e| format!("can't play this file: {e}"))?;
            duration_ms = dec.total_duration().map_or(0, |d| d.as_millis() as u64);
            if skip_ms > 0 {
                sink.append(dec.skip_duration(skip));
            } else {
                sink.append(dec);
            }
        }
        AudioInput::Bytes(bytes) => {
            let dec = Decoder::new(Cursor::new(SharedBytes(bytes.clone()))).map_err(|e| format!("can't play this track: {e}"))?;
            duration_ms = dec.total_duration().map_or(0, |d| d.as_millis() as u64);
            if skip_ms > 0 {
                sink.append(dec.skip_duration(skip));
            } else {
                sink.append(dec);
            }
        }
    }
    Ok((sink, duration_ms))
}

pub fn spawn(hub: Sender<Cmd>) -> (Sender<AudioCmd>, Arc<AudioState>) {
    let (tx, rx) = channel::<AudioCmd>();
    let state = Arc::new(AudioState::default());
    let st = state.clone();
    let _ = std::thread::Builder::new().name("museek-audio".into()).spawn(move || {
        // the stream must be created (and dropped) on this thread
        let device = OutputStream::try_default();
        let (_stream, handle) = match device {
            Ok(d) => d,
            Err(e) => {
                util::log(format!("no audio output device: {e}"));
                st.no_device.store(true, Ordering::Relaxed);
                while rx.recv().is_ok() {} // keep the channel alive; every Load reports the problem
                return;
            }
        };
        let mut sink: Option<Sink> = None;
        let mut input: Option<AudioInput> = None;
        let mut volume = 1.0f32;
        let mut gen = 0u64;
        let mut offset_ms = 0u64;
        let mut ended_sent = true;

        loop {
            let playing = st.playing.load(Ordering::Relaxed);
            let cmd = if playing {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            } else {
                match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => break,
                }
            };

            if let Some(c) = cmd {
                match c {
                    AudioCmd::Load { input: new_input, gen: g } => {
                        if let Some(s) = sink.take() {
                            s.stop();
                        }
                        gen = g;
                        offset_ms = 0;
                        match make_sink(&handle, &new_input, volume, 0) {
                            Ok((s, dur)) => {
                                s.play();
                                sink = Some(s);
                                input = Some(new_input);
                                st.duration_ms.store(dur, Ordering::Relaxed);
                                st.position_ms.store(0, Ordering::Relaxed);
                                st.playing.store(true, Ordering::Relaxed);
                                st.loaded.store(true, Ordering::Relaxed);
                                ended_sent = false;
                            }
                            Err(e) => {
                                util::log(format!("playback failed: {e}"));
                                st.playing.store(false, Ordering::Relaxed);
                                st.loaded.store(false, Ordering::Relaxed);
                                ended_sent = true;
                                let _ = hub.send(Cmd::LocalFailed(gen, e));
                            }
                        }
                    }
                    AudioCmd::Pause => {
                        if let Some(s) = &sink {
                            s.pause();
                            st.playing.store(false, Ordering::Relaxed);
                        }
                    }
                    AudioCmd::Resume => {
                        if let Some(s) = &sink {
                            s.play();
                            if !s.empty() {
                                st.playing.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    AudioCmd::Stop => {
                        if let Some(s) = sink.take() {
                            s.stop();
                        }
                        input = None;
                        ended_sent = true;
                        st.playing.store(false, Ordering::Relaxed);
                        st.loaded.store(false, Ordering::Relaxed);
                        st.position_ms.store(0, Ordering::Relaxed);
                        st.duration_ms.store(0, Ordering::Relaxed);
                    }
                    AudioCmd::Seek(ms) => {
                        if let Some(s) = &sink {
                            if s.try_seek(Duration::from_millis(ms)).is_ok() {
                                offset_ms = 0;
                            } else if let Some(inp) = &input {
                                // this format can't seek in place: rebuild the sink and skip ahead (a moment of decoding)
                                let was_playing = st.playing.load(Ordering::Relaxed);
                                if let Ok((ns, _)) = make_sink(&handle, inp, volume, ms) {
                                    if let Some(old) = sink.take() {
                                        old.stop();
                                    }
                                    if !was_playing {
                                        ns.pause();
                                    }
                                    sink = Some(ns);
                                    offset_ms = ms;
                                    ended_sent = false;
                                }
                            }
                        }
                    }
                    AudioCmd::Volume(v) => {
                        volume = v.clamp(0.0, 1.0);
                        if let Some(s) = &sink {
                            s.set_volume(volume);
                        }
                    }
                }
            }

            if let Some(s) = &sink {
                st.position_ms.store(offset_ms + s.get_pos().as_millis() as u64, Ordering::Relaxed);
                if s.empty() && !ended_sent {
                    ended_sent = true;
                    st.playing.store(false, Ordering::Relaxed);
                    let _ = hub.send(Cmd::LocalEnded(gen));
                }
            }
        }
    });
    (tx, state)
}
