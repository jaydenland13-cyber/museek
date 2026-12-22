#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]
//! Museek (Rust): a glass music overlay for Spotify and Apple Music (via Windows media controls).
mod art;
mod audio;
mod audius;
mod chat;
mod discord;
mod diag;
mod embedded;
mod eq;
mod hub;
mod local;
mod looks;
mod native;
mod lyrics;
mod model;
mod settings;
mod spotify;
mod spplayer;
mod sys;
mod ui;
mod updater;
mod util;
mod voice;
mod winmedia;

use eframe::egui;

fn main() -> eframe::Result<()> {
    // helper-process mode: the hidden Spotify engine (see embedded.rs). Must come before everything else.
    {
        let a: Vec<String> = std::env::args().collect();
        if let Some(i) = a.iter().position(|x| x == "--spotify-engine") {
            let url = a.get(i + 1).cloned().unwrap_or_default();
            let parent = a.get(i + 2).and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
            embedded::run_child(url, parent);
        }
    }
    util::init_log();

    // after an update the old process is still shutting down: wait for it before taking the single-instance lock
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--wait-pid") {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse::<u32>().ok()) {
            sys::wait_for_pid(pid, 15_000);
        }
    }
    if !sys::single_instance() {
        return Ok(());
    }
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write(util::base_dir().join("crash_log.txt"), info.to_string());
    }));

    let store = settings::Store::load();
    let (w, h, x, y, zoom) = {
        let s = store.lock();
        (s.overlay_width as f32, s.overlay_height as f32, s.overlay_x as f32, s.overlay_y as f32, s.ui_scale.clamp(0.7, 1.6))
    };

    // sizes are stored in egui points (they scale with the UI zoom), the window builder wants native units
    let icon = egui::IconData { rgba: ui::app_icon_rgba(64), width: 64, height: 64 };
    let viewport = egui::ViewportBuilder::default()
        .with_title(sys::MAIN_TITLE)
        .with_inner_size([w * zoom, h * zoom])
        .with_position([x * zoom, y * zoom])
        .with_min_inner_size([ui::main_view::MIN_W * zoom, ui::main_view::MIN_H * zoom])
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false)
        .with_icon(icon);

    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Museek", options, Box::new(move |cc| Ok(Box::new(ui::MuseekApp::new(cc, store)))))
}
