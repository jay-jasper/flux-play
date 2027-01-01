//! What only the system itself can do: see-through and click-through windows, hiding from the Dock,
//! noticing meetings, the camera and the microphone. What a system cannot do, [`support`] says, so
//! that the interface offers it nowhere else.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct VisionEvent {
    pub kind: String,
    pub name: String,
    pub count: i32,
}

static EVENTS: OnceLock<Mutex<VecDeque<VisionEvent>>> = OnceLock::new();

fn queue() -> &'static Mutex<VecDeque<VisionEvent>> {
    EVENTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub fn drain_events() -> Vec<VisionEvent> {
    let mut g = match queue().lock() {
        Ok(g) => g,
        Err(_) => return vec![],
    };
    g.drain(..).collect()
}

/// What works on this system.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Support {
    /// Windows stay out of screen captures (NSH does it).
    pub capture: bool,
    pub click_through: bool,
    pub opacity: bool,
    /// Away from the Dock or the taskbar.
    pub dock: bool,
    /// The system tells when headphones go and when the screen is locked.
    pub guards: bool,
    pub camera: bool,
    pub microphone: bool,
}

pub fn support() -> Support {
    let mac = cfg!(target_os = "macos");
    let linux = !mac && !cfg!(target_os = "windows");
    let tools = !linux || (std::env::var_os("DISPLAY").is_some() && ["wmctrl", "xprop"].iter().all(|t| on_path(t)));
    Support { capture: !linux, click_through: !linux, opacity: tools, dock: tools, guards: mac, camera: mac, microphone: mac }
}

fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// How starting the camera or the microphone ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Device {
    On,
    /// The user or the system does not allow it.
    Denied,
    /// There is none, or another app has it.
    Missing,
    /// It was switched off again before it started.
    TakenBack,
}

pub(crate) fn push_event(kind: &str, name: &str, count: i32) {
    if let Ok(mut q) = queue().lock() {
        if q.len() >= 16 {
            q.pop_front();
        }
        q.push_back(VisionEvent {
            kind: kind.to_string(),
            name: name.to_string(),
            count,
        });
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ffi::{CStr, CString, c_char, c_int};
    use super::{Device, push_event};

    type VisionCb = extern "C" fn(*const c_char, *const c_char, c_int);

    unsafe extern "C" {
        fn flux_macos_free(text: *mut c_char);
        fn flux_macos_set_window_alpha(alpha: f64);
        fn flux_macos_set_click_through(enabled: bool);
        fn flux_macos_set_dock_hidden(hidden: bool);
        fn flux_macos_install_system_guards(cb: VisionCb);
        fn flux_macos_meeting_app_running() -> bool;
        fn flux_macos_screen_names() -> *mut c_char;
        fn flux_macos_set_wallpaper(path: *const c_char, index: c_int) -> *mut c_char;
        fn flux_macos_vision_start(turn: i64, gestures: bool, face_guard: bool, cb: VisionCb) -> c_int;
        fn flux_macos_vision_stop(turn: i64);
        fn flux_macos_vision_running() -> bool;
        fn flux_macos_record_start(turn: i64, path: *const c_char) -> c_int;
        fn flux_macos_record_stop(turn: i64) -> bool;
    }

    extern "C" fn on_event(kind: *const c_char, name: *const c_char, count: c_int) {
        let text = |p: *const c_char| if p.is_null() { "" } else { unsafe { CStr::from_ptr(p) }.to_str().unwrap_or_default() };
        push_event(text(kind), text(name), count);
    }

    /// Takes over a text the native half made.
    fn taken(text: *mut c_char) -> Option<String> {
        if text.is_null() {
            return None;
        }
        let own = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
        unsafe { flux_macos_free(text) };
        Some(own)
    }

    fn device(code: c_int) -> Device {
        match code {
            0 => Device::On,
            1 => Device::Denied,
            3 => Device::TakenBack,
            _ => Device::Missing,
        }
    }

    pub fn set_window_alpha(alpha: f64) {
        unsafe { flux_macos_set_window_alpha(alpha) };
    }

    pub fn set_click_through(enabled: bool) {
        unsafe { flux_macos_set_click_through(enabled) };
    }

    pub fn set_dock_hidden(hidden: bool) {
        unsafe { flux_macos_set_dock_hidden(hidden) };
    }

    pub fn install_system_guards() {
        unsafe { flux_macos_install_system_guards(on_event) };
    }

    pub fn meeting_app_running() -> bool {
        unsafe { flux_macos_meeting_app_running() }
    }

    pub fn screen_names() -> Vec<String> {
        let names = taken(unsafe { flux_macos_screen_names() }).unwrap_or_default();
        names.lines().map(str::to_string).collect()
    }

    pub fn set_wallpaper(path: &str, index: i32) -> Result<(), String> {
        let path = CString::new(path).map_err(|_| "图片地址不对".to_string())?;
        taken(unsafe { flux_macos_set_wallpaper(path.as_ptr(), index) }).map_or(Ok(()), Err)
    }

    pub fn vision_start(turn: i64, gestures: bool, face_guard: bool) -> Device {
        device(unsafe { flux_macos_vision_start(turn, gestures, face_guard, on_event) })
    }

    pub fn vision_stop(turn: i64) {
        unsafe { flux_macos_vision_stop(turn) };
    }

    pub fn vision_running() -> bool {
        unsafe { flux_macos_vision_running() }
    }

    pub fn record_start(turn: i64, path: &str) -> Device {
        CString::new(path).map_or(Device::Missing, |p| device(unsafe { flux_macos_record_start(turn, p.as_ptr()) }))
    }

    pub fn record_stop(turn: i64) -> bool {
        unsafe { flux_macos_record_stop(turn) }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use super::Device;

    type HWND = *mut c_void;
    type BOOL = i32;
    type DWORD = u32;
    type LONG_PTR = isize;
    type WNDENUMPROC = unsafe extern "system" fn(HWND, isize) -> BOOL;

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: LONG_PTR = 0x00080000;
    const WS_EX_TRANSPARENT: LONG_PTR = 0x00000020;
    const WS_EX_TOOLWINDOW: LONG_PTR = 0x00000080;
    const WS_EX_APPWINDOW: LONG_PTR = 0x00040000;
    const LWA_ALPHA: DWORD = 0x00000002;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(lpEnumFunc: WNDENUMPROC, lParam: isize) -> BOOL;
        fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut DWORD) -> DWORD;
        fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> LONG_PTR;
        fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: LONG_PTR) -> LONG_PTR;
        fn SetLayeredWindowAttributes(hWnd: HWND, crKey: DWORD, bAlpha: u8, dwFlags: DWORD) -> BOOL;
    }

    fn for_each_own_window(f: impl Fn(HWND)) {
        struct Ctx<'a> {
            pid: DWORD,
            cb: &'a dyn Fn(HWND),
        }
        unsafe extern "system" fn visit(hwnd: HWND, lparam: isize) -> BOOL {
            let ctx = unsafe { &*(lparam as *const Ctx<'_>) };
            let mut win_pid: DWORD = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut win_pid) };
            if win_pid == ctx.pid {
                (ctx.cb)(hwnd);
            }
            1
        }
        let ctx = Ctx { pid: std::process::id(), cb: &f };
        unsafe { EnumWindows(visit, (&ctx as *const Ctx<'_>) as isize) };
    }

    pub fn set_window_alpha(alpha: f64) {
        let byte = (alpha.clamp(0.25, 1.0) * 255.0).round() as u8;
        for_each_own_window(|hwnd| unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if style & WS_EX_LAYERED == 0 {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED);
            }
            SetLayeredWindowAttributes(hwnd, 0, byte, LWA_ALPHA);
        });
    }

    pub fn set_click_through(enabled: bool) {
        for_each_own_window(|hwnd| unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if enabled {
                style | WS_EX_LAYERED | WS_EX_TRANSPARENT
            } else {
                style & !WS_EX_TRANSPARENT
            };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        });
    }

    pub fn set_dock_hidden(hidden: bool) {
        for_each_own_window(|hwnd| unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let next = if hidden {
                (style | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW
            } else {
                (style & !WS_EX_TOOLWINDOW) | WS_EX_APPWINDOW
            };
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        });
    }

    pub fn install_system_guards() {}

    pub fn meeting_app_running() -> bool {
        let out = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let Ok(out) = out else { return false; };
        let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
        const APPS: &[&str] = &[
            "\"zoom.exe\"",
            "\"wemeetapp.exe\"",
            "\"teams.exe\"",
            "\"ms-teams.exe\"",
            "\"feishu.exe\"",
            "\"lark.exe\"",
            "\"dingtalk.exe\"",
            "\"obs64.exe\"",
            "\"obs32.exe\"",
            "\"webex.exe\"",
        ];
        APPS.iter().any(|app| text.contains(app))
    }

    pub fn vision_start(_turn: i64, _gestures: bool, _face_guard: bool) -> Device { Device::Missing }
    pub fn vision_stop(_turn: i64) {}
    pub fn vision_running() -> bool { false }
    pub fn record_start(_turn: i64, _path: &str) -> Device { Device::Missing }
    pub fn record_stop(_turn: i64) -> bool { false }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use std::process::Command;
    use super::Device;

    fn own_x11_window_ids() -> Vec<String> {
        let pid = std::process::id().to_string();
        let Ok(out) = Command::new("wmctrl").arg("-lp").output() else {
            return vec![];
        };
        if !out.status.success() {
            return vec![];
        }
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let mut parts = line.split_whitespace();
                let win_id = parts.next()?;
                let _desktop = parts.next()?;
                let win_pid = parts.next()?;
                if win_pid == pid {
                    Some(win_id.to_string())
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn set_window_alpha(alpha: f64) {
        let clamped = alpha.clamp(0.25, 1.0);
        let opacity = (clamped * (u32::MAX as f64)).round() as u32;
        for id in own_x11_window_ids() {
            let _ = Command::new("xprop")
                .args([
                    "-id",
                    &id,
                    "-f",
                    "_NET_WM_WINDOW_OPACITY",
                    "32c",
                    "-set",
                    "_NET_WM_WINDOW_OPACITY",
                    &opacity.to_string(),
                ])
                .output();
        }
    }

    pub fn set_click_through(_enabled: bool) {}

    pub fn set_dock_hidden(hidden: bool) {
        let action = if hidden {
            "add,skip_taskbar,skip_pager"
        } else {
            "remove,skip_taskbar,skip_pager"
        };
        for id in own_x11_window_ids() {
            let _ = Command::new("wmctrl")
                .args(["-i", "-r", &id, "-b", action])
                .output();
        }
    }

    pub fn install_system_guards() {}

    pub fn meeting_app_running() -> bool {
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return false;
        };
        const APPS: &[&str] = &[
            "zoom",
            "wemeet",
            "teams",
            "teams-for-linux",
            "feishu",
            "lark",
            "dingtalk",
            "obs",
            "webex",
        ];
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(s) = name.to_str() else { continue; };
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
                let proc_name = comm.trim().to_lowercase();
                if APPS.iter().any(|app| proc_name == *app || proc_name.starts_with(app)) {
                    return true;
                }
            }
        }
        false
    }

    pub fn vision_start(_turn: i64, _gestures: bool, _face_guard: bool) -> Device { Device::Missing }
    pub fn vision_stop(_turn: i64) {}
    pub fn vision_running() -> bool { false }
    pub fn record_start(_turn: i64, _path: &str) -> Device { Device::Missing }
    pub fn record_stop(_turn: i64) -> bool { false }
}

pub use platform::{
    install_system_guards, meeting_app_running, record_start, record_stop, set_click_through, set_dock_hidden,
    set_window_alpha, vision_running, vision_start, vision_stop,
};
#[cfg(target_os = "macos")]
pub use platform::{screen_names, set_wallpaper};
