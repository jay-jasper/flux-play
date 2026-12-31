//! Native window privacy controls & offline Apple Vision camera gesture / multi-face guard.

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

#[allow(dead_code)]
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
    use super::{VisionEvent, queue};

    type VisionCb = extern "C" fn(*const c_char, *const c_char, c_int);

    unsafe extern "C" {
        fn flux_macos_set_screen_capture_hidden(hidden: bool);
        fn flux_macos_set_window_alpha(alpha: f64);
        fn flux_macos_set_window_title(title: *const c_char);
        fn flux_macos_set_click_through(enabled: bool);
        fn flux_macos_set_dock_hidden(hidden: bool);
        fn flux_macos_install_system_guards(cb: VisionCb);
        fn flux_macos_meeting_app_running() -> bool;
        fn flux_macos_vision_start(gestures: bool, face_guard: bool, cb: VisionCb) -> bool;
        fn flux_macos_vision_stop();
        fn flux_macos_vision_running() -> bool;
    }

    extern "C" fn on_event(kind: *const c_char, name: *const c_char, count: c_int) {
        let kind = if kind.is_null() { "" } else { unsafe { CStr::from_ptr(kind) }.to_str().unwrap_or_default() };
        let name = if name.is_null() { "" } else { unsafe { CStr::from_ptr(name) }.to_str().unwrap_or_default() };
        if let Ok(mut q) = queue().lock() {
            if q.len() >= 16 {
                q.pop_front();
            }
            q.push_back(VisionEvent {
                kind: kind.to_string(),
                name: name.to_string(),
                count: count as i32,
            });
        }
    }

    pub fn set_screen_capture_hidden(hidden: bool) {
        unsafe { flux_macos_set_screen_capture_hidden(hidden) };
    }

    pub fn set_window_alpha(alpha: f64) {
        unsafe { flux_macos_set_window_alpha(alpha) };
    }

    pub fn set_window_title(title: &str) {
        if let Ok(c) = CString::new(title) {
            unsafe { flux_macos_set_window_title(c.as_ptr()) };
        }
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

    pub fn vision_start(gestures: bool, face_guard: bool) -> bool {
        unsafe { flux_macos_vision_start(gestures, face_guard, on_event) }
    }

    pub fn vision_stop() {
        unsafe { flux_macos_vision_stop() };
    }

    pub fn vision_running() -> bool {
        unsafe { flux_macos_vision_running() }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use super::push_event;

    type HWND = *mut c_void;
    type BOOL = i32;
    type DWORD = u32;
    type LONG_PTR = isize;
    type WNDENUMPROC = unsafe extern "system" fn(HWND, isize) -> BOOL;

    #[repr(C)]
    struct MSG {
        hwnd: HWND,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_LAYERED: LONG_PTR = 0x00080000;
    const WS_EX_TRANSPARENT: LONG_PTR = 0x00000020;
    const WS_EX_TOOLWINDOW: LONG_PTR = 0x00000080;
    const WS_EX_APPWINDOW: LONG_PTR = 0x00040000;
    const LWA_ALPHA: DWORD = 0x00000002;
    const WDA_NONE: DWORD = 0x00000000;
    const WDA_EXCLUDEFROMCAPTURE: DWORD = 0x00000011;
    const MOD_CONTROL: u32 = 0x0002;
    const MOD_SHIFT: u32 = 0x0004;
    const MOD_NOREPEAT: u32 = 0x4000;
    const WM_HOTKEY: u32 = 0x0312;
    const CREATE_NO_WINDOW: u32 = 0x08000000;

    static GUARDS_INSTALLED: AtomicBool = AtomicBool::new(false);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(lpEnumFunc: WNDENUMPROC, lParam: isize) -> BOOL;
        fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut DWORD) -> DWORD;
        fn SetWindowDisplayAffinity(hWnd: HWND, dwAffinity: DWORD) -> BOOL;
        fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> LONG_PTR;
        fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: LONG_PTR) -> LONG_PTR;
        fn SetLayeredWindowAttributes(hWnd: HWND, crKey: DWORD, bAlpha: u8, dwFlags: DWORD) -> BOOL;
        fn SetWindowTextW(hWnd: HWND, lpString: *const u16) -> BOOL;
        fn RegisterHotKey(hWnd: HWND, id: i32, fsModifiers: u32, vk: u32) -> BOOL;
        fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: u32, wMsgFilterMax: u32) -> BOOL;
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

    pub fn set_screen_capture_hidden(hidden: bool) {
        let affinity = if hidden { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        for_each_own_window(|hwnd| unsafe {
            SetWindowDisplayAffinity(hwnd, affinity);
        });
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

    pub fn set_window_title(title: &str) {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        for_each_own_window(|hwnd| unsafe {
            SetWindowTextW(hwnd, wide.as_ptr());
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

    pub fn install_system_guards() {
        if GUARDS_INSTALLED.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = std::thread::Builder::new()
            .name("flux-win-hotkeys".into())
            .spawn(|| unsafe {
                let mods = MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT;
                RegisterHotKey(std::ptr::null_mut(), 1, mods, 0x57); // Ctrl+Shift+W (disguise)
                RegisterHotKey(std::ptr::null_mut(), 2, mods, 0x54); // Ctrl+Shift+T (click_through)
                RegisterHotKey(std::ptr::null_mut(), 3, mods, 0x4F); // Ctrl+Shift+O (office)
                let mut msg = MSG {
                    hwnd: std::ptr::null_mut(),
                    message: 0,
                    wparam: 0,
                    lparam: 0,
                    time: 0,
                    pt_x: 0,
                    pt_y: 0,
                };
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        match msg.wparam {
                            1 => push_event("hotkey", "disguise", 1),
                            2 => push_event("hotkey", "click_through", 1),
                            3 => push_event("hotkey", "office", 1),
                            _ => {}
                        }
                    }
                }
            });
    }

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
            "\"discord.exe\"",
            "\"webex.exe\"",
            "\"slack.exe\"",
        ];
        APPS.iter().any(|app| text.contains(app))
    }

    // Windows uses the cross-platform WebView MediaPipe fallback in the frontend.
    pub fn vision_start(_gestures: bool, _face_guard: bool) -> bool { false }
    pub fn vision_stop() {}
    pub fn vision_running() -> bool { false }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use std::process::Command;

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

    pub fn set_screen_capture_hidden(_hidden: bool) {}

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

    pub fn set_window_title(title: &str) {
        for id in own_x11_window_ids() {
            let _ = Command::new("wmctrl")
                .args(["-i", "-r", &id, "-N", title])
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
            "discord",
            "slack",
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

    // Linux uses the cross-platform WebView MediaPipe fallback in the frontend.
    pub fn vision_start(_gestures: bool, _face_guard: bool) -> bool { false }
    pub fn vision_stop() {}
    pub fn vision_running() -> bool { false }
}

pub use platform::{
    install_system_guards, meeting_app_running, set_click_through, set_dock_hidden,
    set_screen_capture_hidden, set_window_alpha, set_window_title,
    vision_running, vision_start, vision_stop,
};
