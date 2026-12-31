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
    const WDA_NONE: DWORD = 0x00000000;
    const WDA_EXCLUDEFROMCAPTURE: DWORD = 0x00000011;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(lpEnumFunc: WNDENUMPROC, lParam: isize) -> BOOL;
        fn GetWindowThreadProcessId(hWnd: HWND, lpdwProcessId: *mut DWORD) -> DWORD;
        fn SetWindowDisplayAffinity(hWnd: HWND, dwAffinity: DWORD) -> BOOL;
        fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> LONG_PTR;
        fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: LONG_PTR) -> LONG_PTR;
        fn SetLayeredWindowAttributes(hWnd: HWND, crKey: DWORD, bAlpha: u8, dwFlags: DWORD) -> BOOL;
        fn SetWindowTextW(hWnd: HWND, lpString: *const u16) -> BOOL;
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

    pub fn install_system_guards() {}
    pub fn meeting_app_running() -> bool { false }

    // Windows uses the cross-platform WebView MediaPipe fallback in the frontend.
    pub fn vision_start(_gestures: bool, _face_guard: bool) -> bool { false }
    pub fn vision_stop() {}
    pub fn vision_running() -> bool { false }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    pub fn set_screen_capture_hidden(_hidden: bool) {}
    pub fn set_window_alpha(_alpha: f64) {}
    pub fn set_window_title(_title: &str) {}
    pub fn set_click_through(_enabled: bool) {}
    pub fn set_dock_hidden(_hidden: bool) {}
    pub fn install_system_guards() {}
    pub fn meeting_app_running() -> bool { false }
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
