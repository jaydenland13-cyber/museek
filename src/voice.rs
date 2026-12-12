//! Voice commands (push-to-talk). Press the voice hotkey (Ctrl+Alt+V by default), say a command, and Museek runs it.
//!
//! Uses Windows' own speech recognition with a fixed list of phrases (a small grammar file), so it only has to tell a few
//! commands apart. Nothing is recorded or stored by Museek. Windows may need: Settings → Privacy & security → Microphone
//! (allow desktop apps) and → Speech (online speech recognition on); the message on screen says so if it does.
use crate::hub::Cmd;
use crate::model::{lock, SharedRef};
use crate::settings::Store;
use crate::{sys, util};
use eframe::egui;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use windows::core::{Interface, HSTRING};
use windows::Media::SpeechRecognition::{ISpeechRecognitionConstraint, SpeechRecognitionGrammarFileConstraint, SpeechRecognitionResultStatus, SpeechRecognizer};
use windows::Storage::StorageFile;

/// What you can say (shown in Settings).
pub const PHRASES: &[(&str, &str)] = &[
    ("play · resume", "start the music"),
    ("pause · stop", "pause it"),
    ("next · skip · next song", "next song"),
    ("previous · go back", "previous song"),
    ("volume up · louder", "volume up"),
    ("volume down · quieter", "volume down"),
    ("like this song", "like it"),
    ("shuffle · repeat", "toggle them"),
    ("lock · unlock", "lock the overlay"),
    ("hide · show", "hide the overlay"),
    ("open settings · open lyrics", "jump to a tab"),
    ("mini view · full view", "change the size"),
];

const GRAMMAR: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<grammar version="1.0" xml:lang="en-US" root="command" xmlns="http://www.w3.org/2001/06/grammar">
  <rule id="command" scope="public">
    <one-of>
      <item>play</item><item>resume</item><item>pause</item><item>stop</item>
      <item>next</item><item>next song</item><item>skip</item>
      <item>previous</item><item>previous song</item><item>go back</item>
      <item>volume up</item><item>louder</item><item>volume down</item><item>quieter</item>
      <item>like this song</item><item>shuffle</item><item>repeat</item>
      <item>lock</item><item>unlock</item><item>hide</item><item>show</item>
      <item>open settings</item><item>open lyrics</item><item>mini view</item><item>full view</item>
    </one-of>
  </rule>
</grammar>
"#;

fn explain(e: windows::core::Error) -> String {
    let code = e.code().0 as u32;
    match code {
        0x8004_5509 => "turn on Online speech recognition (Windows Settings → Privacy & security → Speech)".to_string(),
        0x8007_0005 => "allow microphone access for desktop apps (Windows Settings → Privacy & security → Microphone)".to_string(),
        _ => format!("{} (0x{code:08X})", e.message()),
    }
}

/// Listens once and returns what was heard ("" = nothing recognised).
fn recognize() -> Result<String, String> {
    let path = util::base_dir().join("voice-commands.grxml");
    std::fs::write(&path, GRAMMAR).map_err(|e| format!("couldn't write the command list: {e}"))?;
    let recognizer = SpeechRecognizer::new().map_err(explain)?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref())).map_err(explain)?.get().map_err(explain)?;
    let constraint = SpeechRecognitionGrammarFileConstraint::Create(&file).map_err(explain)?;
    let as_constraint: ISpeechRecognitionConstraint = constraint.cast().map_err(explain)?;
    recognizer.Constraints().map_err(explain)?.Append(&as_constraint).map_err(explain)?;
    let compiled = recognizer.CompileConstraintsAsync().map_err(explain)?.get().map_err(explain)?;
    if compiled.Status().map_err(explain)? != SpeechRecognitionResultStatus::Success {
        return Err("couldn't prepare the voice commands".into());
    }
    let result = recognizer.RecognizeAsync().map_err(explain)?.get().map_err(explain)?;
    if result.Status().map_err(explain)? != SpeechRecognitionResultStatus::Success {
        return Ok(String::new());
    }
    Ok(result.Text().map_err(explain)?.to_string().trim().to_lowercase())
}

fn say(shared: &SharedRef, ctx: &egui::Context, msg: &str) {
    lock(shared).toast(msg);
    ctx.request_repaint();
}

/// Starts one push-to-talk listen on its own thread.
pub fn listen_once(tx: Sender<Cmd>, shared: SharedRef, ctx: egui::Context, store: Arc<Store>) {
    std::thread::spawn(move || {
        sys::ro_init();
        say(&shared, &ctx, "Listening…");
        match recognize() {
            Ok(text) if text.is_empty() => say(&shared, &ctx, "Didn't catch that — try again"),
            Ok(text) => {
                say(&shared, &ctx, &format!("Heard “{text}”"));
                act(&text, &tx, &shared, &store, &ctx);
            }
            Err(e) => {
                util::log(format!("voice command failed: {e}"));
                say(&shared, &ctx, &format!("Voice: {e}"));
            }
        }
    });
}

fn act(text: &str, tx: &Sender<Cmd>, shared: &SharedRef, store: &Arc<Store>, ctx: &egui::Context) {
    let playing = lock(shared).track.as_ref().map_or(false, |t| t.playing);
    let step = store.lock().volume_step as i32;
    let ui_action = |name: &str| lock(shared).actions.push(name.to_string());
    match text {
        "play" | "resume" => {
            if !playing {
                let _ = tx.send(Cmd::PlayPause);
            }
        }
        "pause" | "stop" => {
            if playing {
                let _ = tx.send(Cmd::PlayPause);
            }
        }
        "next" | "next song" | "skip" => {
            let _ = tx.send(Cmd::Next);
        }
        "previous" | "previous song" | "go back" => {
            let _ = tx.send(Cmd::Prev);
        }
        "volume up" | "louder" => {
            let _ = tx.send(Cmd::VolumeStep(step));
        }
        "volume down" | "quieter" => {
            let _ = tx.send(Cmd::VolumeStep(-step));
        }
        "like this song" => {
            let _ = tx.send(Cmd::ToggleLike);
        }
        "shuffle" => {
            let _ = tx.send(Cmd::ToggleShuffle);
        }
        "repeat" => {
            let _ = tx.send(Cmd::CycleRepeat);
        }
        "lock" => sys::set_locked(true, "voice command"),
        "unlock" => sys::set_locked(false, "voice command"),
        "hide" => sys::set_visible(false),
        "show" => sys::set_visible(true),
        "open settings" => ui_action("customize"),
        "open lyrics" => ui_action("toggle_lyrics"),
        "mini view" => ui_action("mini_view"),
        "full view" => ui_action("full_view"),
        _ => {}
    }
    ctx.request_repaint();
}
