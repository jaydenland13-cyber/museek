//! Win32 integration. The few functions needed are declared by hand (stable ABI), so there is no dependency on a
//! particular `windows` crate version for them.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use base64::Engine;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::OnceLock;

type Hwnd = isize;

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
    fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, value: isize) -> isize;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn ReleaseCapture() -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    fn GetClassNameW(hwnd: Hwnd, buf: *mut u16, max: i32) -> i32;
    fn SetWinEventHook(
        min: u32,
        max: u32,
        module: isize,
        proc_: Option<unsafe extern "system" fn(isize, u32, isize, i32, i32, u32, u32)>,
        pid: u32,
        tid: u32,
        flags: u32,
    ) -> isize;
    fn UnhookWinEvent(hook: isize) -> i32;
    fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *const c_void, initial: i32, name: *const u16) -> isize;
    fn GetLastError() -> u32;
    fn GetCurrentProcess() -> isize;
    fn SetPriorityClass(process: isize, class: u32) -> i32;
    fn SetProcessInformation(process: isize, class: i32, info: *const c_void, size: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn WaitForSingleObject(handle: isize, ms: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        descr: *const u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        descr: *mut *mut u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "runtimeobject")]
extern "system" {
    fn RoInitialize(init_type: i32) -> i32;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct DataBlob {
    cb: u32,
    pb: *mut u8,
}

#[repr(C)]
struct PowerThrottling {
    version: u32,
    control_mask: u32,
    state_mask: u32,
}

const WM_CANCELMODE: u32 = 0x001F;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOACTIVATE: u32 = 0x10;
const SWP_FRAMECHANGED: u32 = 0x20;
const HWND_TOPMOST: Hwnd = -1;
const HWND_NOTOPMOST: Hwnd = -2;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_TOOLWINDOW: isize = 0x80;
const WS_EX_NOACTIVATE: isize = 0x0800_0000;
const EVENT_SYSTEM_FOREGROUND: u32 = 3;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
const WINEVENT_SKIPOWNPROCESS: u32 = 2;
const ERROR_ALREADY_EXISTS: u32 = 183;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
const NORMAL_PRIORITY_CLASS: u32 = 0x20;
const PROCESS_POWER_THROTTLING_INDEX: i32 = 4;
const PROCESS_SYNCHRONIZE: u32 = 0x0010_0000;
const KEYEVENTF_KEYUP: u32 = 2;

pub const MAIN_TITLE: &str = "Museek";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ------------------------------------------------------------------ the overlay window ----
static TOPMOST_WANTED: AtomicBool = AtomicBool::new(true);
static HOOK: AtomicIsize = AtomicIsize::new(0);
static LOCKED: AtomicBool = AtomicBool::new(false);
static FG_EPOCH: AtomicU64 = AtomicU64::new(0);
static AUTO_HIDE: AtomicBool = AtomicBool::new(false);
static AUTO_HIDDEN: AtomicBool = AtomicBool::new(false);
static FULL_FG: AtomicBool = AtomicBool::new(false);
static REPAINT: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static HIDDEN: AtomicBool = AtomicBool::new(false);

/// The overlay's native window, found by its (unique) title.
fn main_window() -> Hwnd {
    unsafe { FindWindowW(std::ptr::null(), wide(MAIN_TITLE).as_ptr()) }
}

pub fn set_topmost(on: bool) {
    TOPMOST_WANTED.store(on, Ordering::Relaxed);
    let h = main_window();
    if h != 0 {
        unsafe {
            SetWindowPos(h, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

fn set_ex_style(flag: isize, on: bool) {
    let h = main_window();
    if h == 0 {
        return;
    }
    unsafe {
        let cur = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let new = if on { cur | flag } else { cur & !flag };
        if new != cur {
            SetWindowLongPtrW(h, GWL_EXSTYLE, new);
            SetWindowPos(h, 0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}

/// Hide from the taskbar / Alt-Tab and never steal focus when clicked.
pub fn apply_overlay_styles() {
    set_ex_style(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, true);
    set_topmost(TOPMOST_WANTED.load(Ordering::Relaxed));
}

/// Allow keyboard focus (for text boxes) or go back to never-activate.
pub fn allow_focus(on: bool) {
    set_ex_style(WS_EX_NOACTIVATE, !on);
    if on {
        let h = main_window();
        if h != 0 {
            unsafe {
                SetForegroundWindow(h);
            }
        }
    }
}

/// The one place the "locked" state lives. `why` goes to the log so an unexpected lock can be traced.
/// (The click-through itself is applied by the UI each frame through the window library, not by raw style flags.)
pub fn set_locked(on: bool, why: &str) {
    let before = LOCKED.swap(on, Ordering::Relaxed);
    if before != on {
        crate::util::log(format!("overlay {} - {why}", if on { "LOCKED" } else { "unlocked" }));
    }
}

pub fn is_locked() -> bool {
    LOCKED.load(Ordering::Relaxed)
}

pub fn is_hidden() -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// Show / hide the overlay window natively (works even while the UI isn't repainting).
pub fn set_visible(visible: bool) {
    let was_hidden = HIDDEN.swap(!visible, Ordering::Relaxed);
    if was_hidden == visible {
        crate::util::log(format!("overlay {}", if visible { "shown" } else { "hidden" }));
    }
    let h = main_window();
    if h != 0 {
        unsafe {
            ShowWindow(h, if visible { 4 } else { 0 }); // SW_SHOWNOACTIVATE / SW_HIDE
        }
        if visible {
            set_topmost(TOPMOST_WANTED.load(Ordering::Relaxed));
        }
    }
}

/// Called whenever the UI should wake up (the UI registers `request_repaint` here).
pub fn set_repaint_hook(f: Box<dyn Fn() + Send + Sync>) {
    let _ = REPAINT.set(f);
}

/// Counts every change of the foreground window; the UI resets anything that might have been left half-done.
/// Is a full-screen app (a game) the foreground window right now?
pub fn fullscreen_in_front() -> bool {
    FULL_FG.load(Ordering::Relaxed)
}

pub fn fg_epoch() -> u64 {
    FG_EPOCH.load(Ordering::Relaxed)
}

/// Hide the overlay while a full-screen app (a game, a video) is in front, show it again afterwards.
pub fn set_hide_in_fullscreen(on: bool) {
    AUTO_HIDE.store(on, Ordering::Relaxed);
    if !on && AUTO_HIDDEN.swap(false, Ordering::Relaxed) {
        set_visible(true);
    }
}

fn class_name(h: Hwnd) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), 64) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Is `h` a window that covers its whole monitor (and isn't the desktop or taskbar)?
fn is_fullscreen(h: Hwnd) -> bool {
    if h == 0 || h == main_window() {
        return false;
    }
    if matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
        return false;
    }
    unsafe {
        let mut r = Rect::default();
        if GetWindowRect(h, &mut r) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(h, 2); // nearest monitor
        let mut mi = MonitorInfo { cb: std::mem::size_of::<MonitorInfo>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0 };
        if mon == 0 || GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        r.left <= mi.monitor.left && r.top <= mi.monitor.top && r.right >= mi.monitor.right && r.bottom >= mi.monitor.bottom
    }
}

unsafe extern "system" fn on_foreground(_h: isize, _event: u32, hwnd: isize, _o: i32, _c: i32, _t: u32, _ti: u32) {
    FG_EPOCH.fetch_add(1, Ordering::Relaxed);
    let me = main_window();
    // Anything we were in the middle of (dragging, resizing, holding the mouse) is cancelled: when focus jumps to a game
    // the mouse-up never reaches us, and the overlay would otherwise stay stuck in that state.
    if me != 0 && hwnd != me {
        ReleaseCapture();
        SendMessageW(me, WM_CANCELMODE, 0, 0);
    }
    let full = is_fullscreen(hwnd);
    FULL_FG.store(full, Ordering::Relaxed);
    // Windows (or a game) sometimes minimises other windows; the overlay has no taskbar button to bring it back, so restore it
    if me != 0 && !HIDDEN.load(Ordering::Relaxed) && IsIconic(me) != 0 {
        ShowWindow(me, 4); // SW_SHOWNOACTIVATE
        crate::util::log("overlay was minimised by Windows - restored it");
    }
    if AUTO_HIDE.load(Ordering::Relaxed) {
        if full {
            if !HIDDEN.load(Ordering::Relaxed) {
                AUTO_HIDDEN.store(true, Ordering::Relaxed);
                set_visible(false);
            }
        } else if AUTO_HIDDEN.swap(false, Ordering::Relaxed) {
            set_visible(true);
        }
    }
    // re-assert "always on top", but don't fight a full-screen game for the top spot
    if TOPMOST_WANTED.load(Ordering::Relaxed) && !full {
        set_topmost(true);
    }
    if let Some(f) = REPAINT.get() {
        f();
    }
}

/// Re-asserts "always on top" whenever another app comes to the front (no polling). Must be called on the UI thread.
pub fn install_foreground_hook() {
    if HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    let h = unsafe {
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
    };
    HOOK.store(h, Ordering::Relaxed);
}

pub fn remove_foreground_hook() {
    let h = HOOK.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            UnhookWinEvent(h);
        }
    }
}

// --------------------------------------------------------------------------- process ----
/// Returns false when another Museek is already running.
pub fn single_instance() -> bool {
    unsafe {
        let m = CreateMutexW(std::ptr::null(), 0, wide("Museek.SingleInstance.Rust").as_ptr());
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        let _ = m; // intentionally kept open for the life of the process
        !already
    }
}

/// Below-normal priority + Windows EcoQoS (efficiency cores). Best effort.
pub fn efficiency_mode(on: bool) {
    unsafe {
        let p = GetCurrentProcess();
        SetPriorityClass(p, if on { BELOW_NORMAL_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS });
        let state = PowerThrottling { version: 1, control_mask: 1, state_mask: if on { 1 } else { 0 } };
        SetProcessInformation(p, PROCESS_POWER_THROTTLING_INDEX, &state as *const _ as *const c_void, std::mem::size_of::<PowerThrottling>() as u32);
    }
}

/// Used after an update: wait for the previous instance to exit.
pub fn wait_for_pid(pid: u32, timeout_ms: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h != 0 {
            WaitForSingleObject(h, timeout_ms);
            CloseHandle(h);
        }
    }
}

/// WinRT needs an initialised apartment on every thread that uses it.
pub fn ro_init() {
    unsafe {
        let _ = RoInitialize(1); // RO_INIT_MULTITHREADED
    }
}

/// Windows volume keys (~2 % per press). Used by the Windows-media source, which can't set an absolute volume.
pub fn press_volume(up: bool, presses: u32) {
    let vk: u8 = if up { 0xAF } else { 0xAE };
    for _ in 0..presses.clamp(1, 25) {
        unsafe {
            keybd_event(vk, 0, 0, 0);
            keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}

// ------------------------------------------------------------------------------ DPAPI ----
/// Encrypts a secret for the current Windows user (same scheme as the C# version, so settings.json is shared).
pub fn protect(secret: &str) -> Option<String> {
    unsafe {
        let input = DataBlob { cb: secret.len() as u32, pb: secret.as_ptr() as *mut u8 };
        let mut out = DataBlob { cb: 0, pb: std::ptr::null_mut() };
        if CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut out) == 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb as *mut c_void);
        Some(base64::engine::general_purpose::STANDARD.encode(bytes))
    }
}

pub fn unprotect(b64: &str) -> Option<String> {
    let mut data = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    unsafe {
        let input = DataBlob { cb: data.len() as u32, pb: data.as_mut_ptr() };
        let mut out = DataBlob { cb: 0, pb: std::ptr::null_mut() };
        if CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), 0, &mut out) == 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec();
        LocalFree(out.pb as *mut c_void);
        String::from_utf8(bytes).ok()
    }
}

// --------------------------------------------------------------------------- autostart ----
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn autostart_enabled() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let exe = std::env::current_exe().ok().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>("Museek"))
        .map(|v| v.trim_matches('"').eq_ignore_ascii_case(&exe))
        .unwrap_or(false)
}

pub fn set_autostart(on: bool) {
    use winreg::{enums::{HKEY_CURRENT_USER, KEY_SET_VALUE}, RegKey};
    let Ok(exe) = std::env::current_exe() else { return };
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
        if on {
            let _ = k.set_value("Museek", &format!("\"{}\"", exe.display()));
        } else {
            let _ = k.delete_value("Museek");
        }
    }
}
