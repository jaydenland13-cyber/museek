//! Museek's own hidden browser engine (WebView2 — the engine Edge uses, installed with Windows 10/11).
//! It opens the Spotify player page from spplayer.rs in a 2×2 window that is off-screen and has no taskbar button, so
//! Spotify plays "inside" Museek with no browser tab and nothing else to keep open.
//!
//! It runs as a separate helper process (this same exe, started with `--spotify-engine <url> <parent-pid>`). That keeps the
//! window library on a main thread, where it belongs, and means that even a hard crash of the browser engine can't take
//! Museek down with it. The helper exits by itself when Museek exits.
//!
//! Built only with the `embedded` feature (on by default). Without it `start` reports that it is unavailable and Museek uses
//! the browser-tab method instead.

#[cfg(feature = "embedded")]
mod real {
    use crate::util;
    use anyhow::{anyhow, Result};
    use std::path::PathBuf;
    use std::process::{Child, Command};
    use std::sync::Mutex;
    use tao::dpi::{LogicalPosition, LogicalSize};
    use tao::event_loop::{ControlFlow, EventLoop};
    use tao::platform::windows::WindowBuilderExtWindows;
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder, WebViewBuilderExtWindows};

    pub struct EmbeddedPlayer {
        child: Mutex<Option<Child>>,
        url: String,
    }

    impl EmbeddedPlayer {
        /// Starts the helper process that hosts the player page.
        pub fn start(url: String) -> Result<EmbeddedPlayer> {
            let player = EmbeddedPlayer { child: Mutex::new(None), url };
            player.spawn()?;
            Ok(player)
        }

        fn spawn(&self) -> Result<()> {
            let exe = std::env::current_exe()?;
            let child = Command::new(exe)
                .arg("--spotify-engine")
                .arg(&self.url)
                .arg(std::process::id().to_string())
                .spawn()
                .map_err(|e| anyhow!("couldn't start the built-in engine: {e}"))?;
            let old = self.child.lock().unwrap_or_else(|e| e.into_inner()).replace(child);
            if let Some(mut old) = old {
                let _ = old.kill();
            }
            Ok(())
        }

        /// Loads the page again (restarts the helper).
        pub fn navigate(&self, _url: String) {
            let _ = self.spawn();
        }

        /// True when the helper process is no longer running (it crashed, or WebView2 is missing).
        pub fn exited(&self) -> bool {
            match self.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                Some(c) => matches!(c.try_wait(), Ok(Some(_))),
                None => true,
            }
        }
    }

    impl Drop for EmbeddedPlayer {
        fn drop(&mut self) {
            if let Some(mut c) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
                let _ = c.kill();
            }
        }
    }

    fn data_dir() -> PathBuf {
        let base = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
        let dir = base.join("Museek").join("WebView2");
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    /// The helper process: one tiny off-screen window with the player page. Never returns.
    pub fn run_child(url: String, parent_pid: u32) -> ! {
        std::panic::set_hook(Box::new(|info| {
            util::log(format!("built-in engine crashed: {info}"));
        }));
        // go away when Museek does
        std::thread::spawn(move || {
            if parent_pid != 0 {
                crate::sys::wait_for_pid(parent_pid, u32::MAX);
            }
            std::process::exit(0);
        });

        let event_loop = EventLoop::new();
        let window = match WindowBuilder::new()
            .with_title("Museek audio engine")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(2.0, 2.0))
            .with_position(LogicalPosition::new(-32000.0, -32000.0))
            .with_skip_taskbar(true)
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                util::log(format!("built-in engine: window failed: {e}"));
                std::process::exit(2);
            }
        };

        let mut context = WebContext::new(Some(data_dir()));
        // allow audio without a click; don't let Windows treat the off-screen window as hidden (that would throttle it)
        let args = "--autoplay-policy=no-user-gesture-required --disable-features=CalculateNativeWinOcclusion,msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-background-timer-throttling --disable-renderer-backgrounding";
        let webview = match WebViewBuilder::with_web_context(&mut context).with_url(url).with_additional_browser_args(args).build(&window) {
            Ok(v) => v,
            Err(e) => {
                util::log(format!("built-in engine: WebView2 failed (is the Edge WebView2 Runtime installed?): {e}"));
                std::process::exit(3);
            }
        };

        event_loop.run(move |_event, _, control_flow| {
            *control_flow = ControlFlow::Wait;
            let _keep_alive = (&window, &context, &webview);
        });
    }
}

#[cfg(feature = "embedded")]
pub use real::{run_child, EmbeddedPlayer};

#[cfg(not(feature = "embedded"))]
pub struct EmbeddedPlayer;

#[cfg(not(feature = "embedded"))]
impl EmbeddedPlayer {
    pub fn start(_url: String) -> anyhow::Result<EmbeddedPlayer> {
        Err(anyhow::anyhow!("this build has no built-in engine"))
    }
    pub fn navigate(&self, _url: String) {}
    pub fn exited(&self) -> bool {
        true
    }
}

#[cfg(not(feature = "embedded"))]
pub fn run_child(_url: String, _parent_pid: u32) -> ! {
    std::process::exit(2)
}
