//! The audio engine: one thread owns the sound device and the current track. Commands come in over a channel; while a track
//! is playing it wakes 4× a second to update the position and to notice when the song has ended. While paused or idle it
//! sleeps completely (zero CPU).
//!
//! Volume: a perceptual curve (so the slider feels even) from 0 to 200 %. Above 100 % the sound is boosted and passed
//! through a soft limiter, so loud songs get louder without harsh clipping.
use crate::hub::Cmd;
use crate::util;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// The final gain (use `gain_for`).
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

/// Slider position (1.0 = 100 %, up to 2.0 = 200 %) → gain. Up to 100 % the curve is squared (quiet end gets fine control);
/// above 100 % it adds up to +9.5 dB of boost.
pub fn gain_for(fraction: f32) -> f32 {
    let f = fraction.clamp(0.0, 2.0);
    if f <= 1.0 { f * f } else { 1.0 + (f - 1.0) * 2.0 }
}

fn soft_clip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.8 {
        x
    } else {
        x.signum() * (0.8 + 0.2 * ((a - 0.8) / 0.2).tanh())
    }
}

/// Applies the (smoothly changing) volume and, when boosting, a soft limiter.
struct Boost<S: Source<Item = f32>> {
    inner: S,
    gain: Arc<AtomicU32>,
    current: f32,
}

impl<S: Source<Item = f32>> Boost<S> {
    fn new(inner: S, gain: Arc<AtomicU32>) -> Self {
        let current = f32::from_bits(gain.load(Ordering::Relaxed));
        Boost { inner, gain, current }
    }
}

impl<S: Source<Item = f32>> Iterator for Boost<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let x = self.inner.next()?;
        let target = f32::from_bits(self.gain.load(Ordering::Relaxed));
        self.current += (target - self.current) * 0.0015; // glide to the new volume: no clicks when it changes
        let y = x * self.current;
        Some(if self.current > 1.0 { soft_clip(y) } else { y })
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S: Source<Item = f32>> Source for Boost<S> {
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.inner.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)
    }
}

struct SharedBytes(Arc<Vec<u8>>);
impl AsRef<[u8]> for SharedBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

fn append_source<S>(sink: &Sink, source: S, gain: &Arc<AtomicU32>, skip_ms: u64)
where
    S: Source<Item = i16> + Send + 'static,
{
    let converted = source.convert_samples::<f32>();
    if skip_ms > 0 {
        sink.append(Boost::new(converted.skip_duration(Duration::from_millis(skip_ms)), gain.clone()));
    } else {
        sink.append(Boost::new(converted, gain.clone()));
    }
}

fn make_sink(handle: &OutputStreamHandle, input: &AudioInput, gain: &Arc<AtomicU32>, skip_ms: u64) -> Result<(Sink, u64), String> {
    let sink = Sink::try_new(handle).map_err(|e| format!("audio device: {e}"))?;
    let duration_ms;
    match input {
        AudioInput::File(path) => {
            let file = File::open(path).map_err(|e| format!("can't open the file: {e}"))?;
            let dec = Decoder::new(BufReader::new(file)).map_err(|e| format!("can't play this file: {e}"))?;
            duration_ms = dec.total_duration().map_or(0, |d| d.as_millis() as u64);
            append_source(&sink, dec, gain, skip_ms);
        }
        AudioInput::Bytes(bytes) => {
            let dec = Decoder::new(Cursor::new(SharedBytes(bytes.clone()))).map_err(|e| format!("can't play this track: {e}"))?;
            duration_ms = dec.total_duration().map_or(0, |d| d.as_millis() as u64);
            append_source(&sink, dec, gain, skip_ms);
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
        let (mut stream_keep, mut handle) = match device {
            Ok(d) => d,
            Err(e) => {
                util::log(format!("no audio output device: {e}"));
                st.no_device.store(true, Ordering::Relaxed);
                while rx.recv().is_ok() {} // keep the channel alive; every Load reports the problem
                return;
            }
        };
        let gain = Arc::new(AtomicU32::new(gain_for(0.6).to_bits()));
        let mut sink: Option<Sink> = None;
        let mut input: Option<AudioInput> = None;
        let mut gen = 0u64;
        let mut offset_ms = 0u64;
        let mut ended_sent = true;
        let mut last_active = Instant::now();

        loop {
            let playing = st.playing.load(Ordering::Relaxed);
            if playing {
                last_active = Instant::now();
            }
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
                        let _ = &stream_keep;
                        gen = g;
                        offset_ms = 0;
                        // After a long pause (headphones swapped, default device changed) or on any error, open the
                        // current default output again, then retry once.
                        let mut result = if !playing && last_active.elapsed() > Duration::from_secs(60) {
                            Err("audio device: reopening".to_string())
                        } else {
                            make_sink(&handle, &new_input, &gain, 0)
                        };
                        if result.is_err() {
                            if let Ok((fresh_stream, fresh_handle)) = OutputStream::try_default() {
                                stream_keep = fresh_stream;
                                handle = fresh_handle;
                                result = make_sink(&handle, &new_input, &gain, 0);
                            }
                        }
                        last_active = Instant::now();
                        match result {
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
                                if let Ok((ns, _)) = make_sink(&handle, inp, &gain, ms) {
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
                    AudioCmd::Volume(g) => {
                        gain.store(g.clamp(0.0, 4.0).to_bits(), Ordering::Relaxed);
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
