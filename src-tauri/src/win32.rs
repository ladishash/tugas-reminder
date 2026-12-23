//! The few Windows functions the widget needs. Window handles are plain
//! numbers (isize) here, so they can be passed between threads.

use std::collections::HashSet;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub type Rect = (i32, i32, i32, i32); // left, top, right, bottom

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub handle: isize,
    pub rect: Rect,
    /// Without the taskbar.
    pub work: Rect,
    pub primary: bool,
    /// 1.0 = 100 %, 1.5 = 150 %, ...
    pub scale: f64,
}

/// Shell and system windows that never count as "using" a monitor.
const IGNORED: [&str; 13] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "XamlExplorerHostIslandWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "NotifyIconOverflowWindow",
    "#32768",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "TaskListThumbnailWnd",
    "Xaml_WindowedPopupClass",
];

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn tuple(r: RECT) -> Rect {
    (r.left, r.top, r.right, r.bottom)
}

/// All monitors, the main one first.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(h: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> i32 {
        unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(h, &mut mi) != 0 {
                let (mut x, mut y) = (96, 96);
                GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                (*(out as *mut Vec<Monitor>)).push(Monitor {
                    handle: h as isize,
                    rect: tuple(mi.rcMonitor),
                    work: tuple(mi.rcWork),
                    primary: mi.dwFlags & 1 != 0,
                    scale: x.max(1) as f64 / 96.0,
                });
            }
        }
        1
    }
    let mut v: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM) };
    v.sort_by_key(|m| (!m.primary, m.rect.0, m.rect.1));
    v
}

pub fn class_name(h: isize) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetClassNameW(h as HWND, buf.as_mut_ptr(), 256) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn pid_of(h: isize) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h as HWND, &mut pid) };
    pid
}

fn cloaked(h: isize) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(h as HWND, 14, &mut v as *mut _ as *mut _, 4) };
    v != 0
}

/// Windows of other apps that are fullscreen (or maximized) on this monitor.
pub fn busy_windows(mon: &Monitor, maximized_too: bool) -> HashSet<isize> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> i32 {
        unsafe { (*(out as *mut Vec<isize>)).push(h as isize) };
        1
    }
    let mut all: Vec<isize> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut all as *mut _ as LPARAM) };
    all.retain(|&h| unsafe {
        let w = h as HWND;
        if IsWindowVisible(w) == 0 || IsIconic(w) != 0 || pid_of(h) == std::process::id() {
            return false;
        }
        let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0
            || GetWindowTextLengthW(w) == 0
            || cloaked(h)
            || IGNORED.contains(&class_name(h).as_str())
            || monitor_of(h) != mon.handle
        {
            return false;
        }
        let r = window_rect(h).unwrap_or_default();
        let m = mon.rect;
        let fullscreen = r.0 <= m.0 && r.1 <= m.1 && r.2 >= m.2 && r.3 >= m.3;
        fullscreen || (maximized_too && IsZoomed(w) != 0)
    });
    all.into_iter().collect()
}

pub fn monitor_of(h: isize) -> isize {
    unsafe { MonitorFromWindow(h as HWND, 2) as isize } // 2 = the nearest one
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Active {
    /// Our own widget.
    Own,
    /// Another app, on this monitor.
    App { monitor: isize, window: isize },
    /// Desktop, taskbar, Alt-Tab, Start menu: nothing changes.
    Other(isize),
}

pub fn active_window() -> Active {
    let h = unsafe { GetForegroundWindow() } as isize;
    if h == 0 {
        Active::Other(0)
    } else if pid_of(h) == std::process::id() {
        Active::Own
    } else if unsafe { IsWindowVisible(h as HWND) } == 0 || IGNORED.contains(&class_name(h).as_str()) {
        Active::Other(h)
    } else {
        Active::App { monitor: monitor_of(h), window: h }
    }
}

pub fn mouse_down() -> bool {
    unsafe { (GetAsyncKeyState(1) | GetAsyncKeyState(2)) < 0 }
}

pub fn window_rect(h: isize) -> Option<Rect> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    (unsafe { GetWindowRect(h as HWND, &mut r) } != 0).then(|| tuple(r))
}

pub fn window_scale(h: isize) -> f64 {
    match unsafe { GetDpiForWindow(h as HWND) } {
        0 => 1.0,
        d => d as f64 / 96.0,
    }
}

const QUIET: u32 = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;

pub fn move_to(h: isize, x: i32, y: i32) {
    unsafe { SetWindowPos(h as HWND, null_mut(), x, y, 0, 0, QUIET | SWP_NOSIZE) };
}

pub fn place(h: isize, x: i32, y: i32, w: i32, height: i32) {
    unsafe { SetWindowPos(h as HWND, null_mut(), x, y, w, height, QUIET) };
}

pub fn focus(h: isize) {
    unsafe { SetForegroundWindow(h as HWND) };
}

/// Rounded corners on Windows 11 (does nothing on 10).
pub fn round_corners(h: isize) {
    let v = 2u32;
    unsafe { DwmSetWindowAttribute(h as HWND, 33, &v as *const _ as *const _, 4) };
}

pub fn taskbar_exists() -> bool {
    unsafe { !FindWindowW(wide("Shell_TrayWnd").as_ptr(), null()).is_null() }
}

pub fn set_app_id(id: &str) {
    unsafe { SetCurrentProcessExplicitAppUserModelID(wide(id).as_ptr()) };
}

/// Opens a web page or a folder.
pub fn open(target: &str) {
    unsafe {
        ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
}

pub fn error_box(text: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Tugas Reminder").as_ptr(), MB_OK | MB_ICONERROR)
    };
}

/// True if this is the only running copy (the Python version counts too).
/// The handle is left open on purpose: Windows frees it when the app ends.
pub fn only_copy(name: &str) -> bool {
    unsafe { !CreateMutexW(null(), 0, wide(name).as_ptr()).is_null() && GetLastError() != ERROR_ALREADY_EXISTS }
}

/// Calls `f` every time another copy of the app asks this one to show itself.
pub fn on_show_request(name: &str, f: impl Fn() + Send + 'static) {
    let name = wide(name);
    std::thread::spawn(move || unsafe {
        let ev = CreateEventW(null(), 0, 0, name.as_ptr());
        while !ev.is_null() && WaitForSingleObject(ev, INFINITE) == 0 {
            f();
        }
    });
}

/// Asks the running copy to show itself. False if it doesn't listen.
pub fn request_show(name: &str) -> bool {
    unsafe {
        let ev = OpenEventW(EVENT_MODIFY_STATE, 0, wide(name).as_ptr());
        AllowSetForegroundWindow(ASFW_ANY);
        !ev.is_null() && SetEvent(ev) != 0
    }
}
