# Museek

A small glass music overlay for Windows: a floating, always-on-top player that follows what you listen to.
Written in Rust.

**Download:** grab `Museek.exe` from the [latest release](https://github.com/jaydenland13-cyber/museek-releases/releases/latest) — no installer, nothing else needed.
(Windows will say "unknown publisher" the first time: *More info → Run anyway*.)

## What it plays
- **Apple Music, YouTube Music, VLC, browsers…** — anything Windows shows in its media pop-up (no login).
- **Your own music** — add a folder; mp3, flac, wav, ogg, m4a, aac, with tags and cover art.
- **Discover** — free music from independent artists on [Audius](https://audius.co).
- **Spotify** *(personal use only, needs Spotify Premium and your own free Spotify developer app)* —
  search, liked songs and playlists, played inside Museek.

## Features
Eight looks with live previews · Discord status · media keys · drag-and-drop music · volume boost to 200% in the built-in player · "What's new" after every update · voice commands (push to talk, Ctrl+Alt+V) · synced lyrics · queue, shuffle, repeat · global hotkeys · tray icon ·
command palette (Ctrl+Alt+P) · lock/click-through · mini view · hide in full-screen games ·
high-contrast, reduced motion and UI size options · in-app updates.

## Spotify setup
1. Create an app at <https://developer.spotify.com/dashboard> (redirect URI `http://127.0.0.1:8888/callback`).
2. Paste its Client ID in Museek (welcome screen or Settings → Account) and sign in.

Spotify limits such apps to **personal, non-commercial use and five users**, so every person needs their own app.
Museek's Spotify features must not be used commercially.

## Build from source
Install Rust (<https://rustup.rs>) and the Visual Studio C++ Build Tools, then:

    cargo run --release                          # normal build
    build-release.bat                            # makes Museek.exe + prints its SHA-256
    cargo run --release --features native-spotify  # adds the OPTIONAL, UNOFFICIAL native Spotify player

The native Spotify player is off by default and **goes against Spotify's terms** (your account could be limited);
Museek shows a warning you must accept before it can be turned on. It is not in the released `Museek.exe`.

## Privacy
Museek has no server and collects nothing. Your settings stay in `settings.json` next to the exe.
Network requests go only to the services you use: Spotify, Audius, lrclib.net (lyrics),
Google (only if you add a Gemini key for the chat) and GitHub (update checks).

## Disclaimer
Not affiliated with, endorsed by or sponsored by Spotify, Apple, Audius or Google.
Lyrics come from a community database and are shown for personal use. See `LICENSE`.
