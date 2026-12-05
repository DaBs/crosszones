use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetWindowInfo, GetWindowRect, IsZoomed, SetWindowPos,
    ShowWindow, WindowFromPoint, GA_ROOT, HWND_NOTOPMOST, HWND_TOPMOST, MONITORINFOF_PRIMARY,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, WINDOWINFO, WS_EX_TOPMOST,
};

use super::{label_safe, Monitor, Platform};
use crate::snapping::geometry::ScreenDimensions;
use crate::snapping::window_rect::WindowRect;

/// A top-level window. Stored as an integer so it can be sent between threads (window
/// handles are global identifiers, not pointers into our memory).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hwnd(isize);

impl Hwnd {
    fn handle(self) -> HWND {
        HWND(self.0 as *mut _)
    }

    fn from_handle(hwnd: HWND) -> Option<Self> {
        (!hwnd.0.is_null()).then_some(Self(hwnd.0 as isize))
    }

    /// The top-level window at a point on the screen
    pub fn at_point(x: i32, y: i32) -> Option<Self> {
        // WindowFromPoint returns the deepest child window (a button, a text field, ...),
        // but only top-level windows can be snapped
        let hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
        let child = Self::from_handle(hwnd)?;
        Self::from_handle(unsafe { GetAncestor(hwnd, GA_ROOT) }).or(Some(child))
    }
}

pub struct Windows;

/// The rect that includes the invisible resize borders, which is what SetWindowPos uses
fn outer_rect(hwnd: HWND) -> Result<RECT, String> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }
        .map_err(|e| format!("Failed to get window rect: {}", e))?;
    Ok(rect)
}

/// The visible frame, without the invisible resize borders of Windows 10 and later.
///
/// Both this and GetWindowRect are in physical pixels for our (per-monitor DPI aware)
/// process, so the borders are simply the difference between the two.
fn visible_rect(hwnd: HWND) -> Result<RECT, String> {
    let mut frame = RECT::default();
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    match result {
        Ok(()) => Ok(frame),
        // Windows without a DWM frame have no invisible borders
        Err(_) => outer_rect(hwnd),
    }
}

fn to_window_rect(rect: RECT) -> WindowRect {
    WindowRect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

fn to_screen(rect: RECT) -> ScreenDimensions {
    ScreenDimensions {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

fn is_topmost(hwnd: HWND) -> bool {
    let mut info = WINDOWINFO {
        cbSize: std::mem::size_of::<WINDOWINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowInfo(hwnd, &mut info) }.is_err() {
        return false;
    }
    info.dwExStyle.0 & WS_EX_TOPMOST.0 != 0
}

fn set_topmost(hwnd: HWND, topmost: bool) {
    let insert_after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(insert_after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

fn monitor_info(monitor: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) };
    if !ok.as_bool() {
        return None;
    }
    let name_len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    let name = String::from_utf16_lossy(&info.szDevice[..name_len]);
    Some(Monitor {
        id: label_safe(&name),
        bounds: to_screen(info.monitorInfo.rcMonitor),
        work_area: to_screen(info.monitorInfo.rcWork),
    })
}

extern "system" fn collect_monitor(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let monitors = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
    monitors.push(monitor);
    TRUE
}

fn is_primary(monitor: HMONITOR) -> bool {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool()
        && info.dwFlags & MONITORINFOF_PRIMARY != 0
}

impl Platform for Windows {
    type Window = Hwnd;

    fn frontmost_window() -> Result<Hwnd, String> {
        Hwnd::from_handle(unsafe { GetForegroundWindow() })
            .ok_or_else(|| "Failed to get foreground window".to_string())
    }

    fn window_rect(window: &Hwnd) -> Result<WindowRect, String> {
        visible_rect(window.handle()).map(to_window_rect)
    }

    fn set_window_rect(window: &Hwnd, rect: WindowRect) -> Result<(), String> {
        let hwnd = window.handle();
        let outer = outer_rect(hwnd)?;
        let visible = visible_rect(hwnd)?;

        // The invisible borders on each side. They are not always symmetric.
        let left = visible.left - outer.left;
        let top = visible.top - outer.top;
        let right = outer.right - visible.right;
        let bottom = outer.bottom - visible.bottom;

        unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.x - left,
                rect.y - top,
                rect.width + left + right,
                rect.height + top + bottom,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .map_err(|e| format!("Failed to set window position: {}", e))
    }

    fn prepare_to_snap(window: &Hwnd) {
        // A maximized window can't be resized with SetWindowPos
        let hwnd = window.handle();
        if unsafe { IsZoomed(hwnd) }.as_bool() {
            let _ = unsafe { ShowWindow(hwnd, SW_RESTORE) };
            // Give the window a moment to process the restore
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn window_id(window: &Hwnd) -> String {
        format!("{:#x}", window.0)
    }

    fn monitors() -> Vec<Monitor> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        let _ = unsafe {
            EnumDisplayMonitors(
                None,
                None,
                Some(collect_monitor),
                LPARAM(&mut handles as *mut _ as isize),
            )
        };
        // The primary monitor first
        handles.sort_by_key(|&monitor| !is_primary(monitor));
        handles.into_iter().filter_map(monitor_info).collect()
    }

    fn keep_above_overlay(window: &Hwnd) -> bool {
        let hwnd = window.handle();
        if is_topmost(hwnd) {
            // Already on top, possibly because the user made it so: leave it that way
            return false;
        }
        set_topmost(hwnd, true);
        true
    }

    fn release_above_overlay(window: &Hwnd) {
        set_topmost(window.handle(), false);
    }
}

#[cfg(test)]
mod tests;
