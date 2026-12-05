//! Real-window integration tests for the Windows snapping backend.
//!
//! Each test creates a real top-level Win32 window, snaps it through the production entry
//! point (`snapping::snap` with the Windows platform), then asks DWM where the *visible* frame ended up. This
//! exercises the parts the pure geometry tests can't: invisible resize borders, maximized
//! windows, DPI awareness and the monitor work area.
//!
//! Requires an interactive desktop (GitHub's `windows-latest` runners have one). Windows will
//! briefly appear on screen while these run.

use std::sync::Mutex;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IsZoomed, PeekMessageW,
    RegisterClassW, ShowWindow, TranslateMessage, MSG, PM_REMOVE, SW_MAXIMIZE, SW_SHOWNOACTIVATE,
    WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_POPUP,
};

use super::{Hwnd, Windows};
use crate::snapping::action::LayoutAction as A;
use crate::snapping::snap;
use crate::snapping::window_rect::WindowRect;

/// Tests share the desktop (and the snapping restore store), so run them one at a time.
static DESKTOP: Mutex<()> = Mutex::new(());

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// A real top-level window, destroyed on drop.
struct TestWindow(HWND);

impl TestWindow {
    fn new(style: WINDOW_STYLE) -> Self {
        // Match the real app: Tauri apps are per-monitor DPI aware (v2). Fails harmlessly if
        // already set for this process.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let class = w!("CrossZonesTestWindow");
        let hinstance = unsafe { GetModuleHandleW(None) }.expect("GetModuleHandleW");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: class,
            ..Default::default()
        };
        // Returns 0 if already registered by an earlier test, which is fine.
        unsafe { RegisterClassW(&wc) };

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                class,
                w!("CrossZones test window"),
                style,
                150,
                120,
                640,
                480,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
        }
        .expect("CreateWindowExW");

        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        pump_messages();
        TestWindow(hwnd)
    }

    fn snap(&self, action: A) {
        snap::<Windows>(action.clone(), None, &Hwnd(self.0 .0 as isize))
            .unwrap_or_else(|e| panic!("snap {:?} failed: {}", action, e));
        pump_messages();
    }

    /// The frame the user sees, excluding Windows 10/11 invisible resize borders.
    fn visible_frame(&self) -> WindowRect {
        let mut r = RECT::default();
        unsafe {
            DwmGetWindowAttribute(
                self.0,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut _ as *mut std::ffi::c_void,
                std::mem::size_of::<RECT>() as u32,
            )
        }
        .expect("DwmGetWindowAttribute");
        WindowRect { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top }
    }

    fn work_area(&self) -> RECT {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let monitor = MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST);
            assert!(GetMonitorInfoW(monitor, &mut info).as_bool(), "GetMonitorInfoW");
        }
        info.rcWork
    }

    /// Expected visible frame for a fixed layout, computed independently of `common.rs`.
    fn expected(&self, action: &A) -> WindowRect {
        let wa = self.work_area();
        let (x, y, w, h) = (wa.left, wa.top, wa.right - wa.left, wa.bottom - wa.top);
        let r = |dx, dy, width, height| WindowRect { x: x + dx, y: y + dy, width, height };
        match action {
            A::LeftHalf => r(0, 0, w / 2, h),
            A::RightHalf => r(w / 2, 0, w / 2, h),
            A::TopHalf => r(0, 0, w, h / 2),
            A::BottomHalf => r(0, h / 2, w, h / 2),
            A::TopLeft => r(0, 0, w / 2, h / 2),
            A::BottomRight => r(w / 2, h / 2, w / 2, h / 2),
            A::CenterThird => r(w / 3, 0, w / 3, h),
            A::LastTwoThirds => r(w / 3, 0, 2 * w / 3, h),
            A::Maximize => r(0, 0, w, h),
            other => panic!("no expectation for {:?}", other),
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
        pump_messages();
    }
}

fn pump_messages() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    DESKTOP.lock().unwrap_or_else(|e| e.into_inner())
}

const LAYOUTS: [A; 9] = [
    A::LeftHalf,
    A::RightHalf,
    A::TopHalf,
    A::BottomHalf,
    A::TopLeft,
    A::BottomRight,
    A::CenterThird,
    A::LastTwoThirds,
    A::Maximize,
];

#[test]
fn standard_window_visible_frame_matches_layout() {
    let _g = lock();
    let win = TestWindow::new(WS_OVERLAPPEDWINDOW);
    // One window, many snaps in a row: also catches drift between successive snaps.
    for action in LAYOUTS {
        win.snap(action.clone());
        assert_eq!(win.visible_frame(), win.expected(&action), "{:?}", action);
    }
}

#[test]
fn borderless_window_visible_frame_matches_layout() {
    let _g = lock();
    let win = TestWindow::new(WS_POPUP);
    for action in LAYOUTS {
        win.snap(action.clone());
        assert_eq!(win.visible_frame(), win.expected(&action), "{:?}", action);
    }
}

#[test]
fn repeated_snaps_are_stable() {
    let _g = lock();
    let win = TestWindow::new(WS_OVERLAPPEDWINDOW);
    win.snap(A::LeftHalf);
    let first = win.visible_frame();
    for i in 0..5 {
        win.snap(A::LeftHalf);
        assert_eq!(win.visible_frame(), first, "drifted after {} extra snaps", i + 1);
    }
}

#[test]
fn maximized_window_can_be_snapped() {
    let _g = lock();
    let win = TestWindow::new(WS_OVERLAPPEDWINDOW);
    unsafe {
        let _ = ShowWindow(win.0, SW_MAXIMIZE);
    }
    pump_messages();
    assert!(unsafe { IsZoomed(win.0) }.as_bool(), "precondition: window is maximized");

    win.snap(A::LeftHalf);
    assert!(!unsafe { IsZoomed(win.0) }.as_bool(), "window is still maximized after snapping");
    assert_eq!(win.visible_frame(), win.expected(&A::LeftHalf));
}

#[test]
fn restore_returns_to_original_frame() {
    let _g = lock();
    let win = TestWindow::new(WS_OVERLAPPEDWINDOW);
    let original = win.visible_frame();
    win.snap(A::RightHalf);
    assert_ne!(win.visible_frame(), original, "precondition: snap moved the window");
    win.snap(A::Restore);
    assert_eq!(win.visible_frame(), original);
}
