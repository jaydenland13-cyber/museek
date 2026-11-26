# Museek (Rust)

A glass music overlay for **Spotify** and **Apple Music / any Windows media app**. This is the Rust port of the C# version,
built with egui (UI), blocking `ureq` HTTP on worker threads, and the Windows media-session API (WinRT).

> **Status: first Rust build, never compiled by its author.** It was written without a compiler available. Expect a handful
> of compile errors on the first `cargo build` — copy the error text and they get fixed quickly.

## Build
1. Install Rust: https://rustup.rs (choose the default MSVC toolchain). It will ask for the *Visual Studio Build Tools*
   with the "Desktop development with C++" workload — install that too.
2. In this folder: `cargo run --release` (first build downloads crates and takes several minutes; needs internet).
3. Shareable single file: run `build-release.bat` → `Museek.exe` (+ SHA-256).

## What is ported
| Area | Rust |
|---|---|
| Overlay window | transparent, always-on-top, no taskbar button, never steals focus, drag, free resize on all edges, mini view, click-through lock |
| Sources | Spotify (PKCE sign-in, queue, search & play, add to queue, likes, volume, shuffle, repeat, seek) and Windows media (Apple Music etc.) |
| Tabs | Up Next, Lyrics (synced, click to seek), Chat (Gemini + "play something chill"), Visuals (+ Equalizer APO presets), Customize |
| Looks | all 8 looks with live previews, undo, density, colours, opacity, radii, borders, glow, play-button styles |
| Accessibility | high contrast, reduce motion, UI size 70–160 % |
| App | welcome / "welcome back" screen, tour, command palette (Ctrl+Alt+P), global hotkeys, tray icon, autostart, single instance, daily update check + in-app updater (GitHub release) |
| Compatibility | reads the C# `settings.json` and `.spotify_cache` — no new setup, no re-login |

## Not ported yet
- Voice commands and spoken replies (the C# build uses System.Speech; the Rust route is WinRT speech APIs)
- Share card (PNG export)
- The C# built-in player and web player → to be replaced by the planned **native Rust player** (rodio/symphonia)
- Pop-out widget windows, snap-to-edge while dragging, hotkey editing UI (edit `Hotkeys` in settings.json)

## Layout
`src/hub.rs` music thread · `spotify.rs` · `winmedia.rs` · `sys.rs` Win32 · `settings.rs` · `looks.rs` · `updater.rs` ·
`ui/` egui views (main_view, tabs, customize, welcome, palette, draw, theme).

Before publishing, set `DEFAULT_UPDATE_URL` in `src/updater.rs` (e.g. `https://api.github.com/repos/YOU/Museek/releases/latest`).
Never commit `settings.json`, `.spotify_cache` or `.env`.
