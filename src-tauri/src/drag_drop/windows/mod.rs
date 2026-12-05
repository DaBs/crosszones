use std::sync::{LazyLock, Mutex, Arc};
use std::thread;
use std::time::Duration;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
use willhook::{InputEvent, MouseButton, MouseButtonPress, MouseClick, MouseEvent, MouseEventType, MouseMoveEvent, MousePressEvent, mouse_hook};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        UI::{
            WindowsAndMessaging::{
                GetAncestor, GetWindowInfo, GetWindowRect, SetWindowPos, WindowFromPoint, GA_ROOT,
                HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WINDOWINFO,
                WS_EX_TOPMOST,
            },
            Input::KeyboardAndMouse::GetAsyncKeyState,
        },
    },
};
use crate::store::settings::SettingsStore;
use crate::store::zone_layouts;
use crate::snapping::action::LayoutAction;
use crate::snapping::window_rect::WindowRect;
use crate::snapping::windows::snap_window_with_handle;
use crate::drag_drop::move_detection::MoveDetector;
use crate::drag_drop::overlay::ZoneOverlay;
use crate::window::windows::get_screen_dimensions_for_window;

/// State of the current left-button press, from button down to button up
struct DragState {
    /// The top-level window under the cursor when the button was pressed
    hwnd: isize,
    /// The window's rect when the button was pressed
    start_rect: WindowRect,
    /// Detects whether the window is actually being moved
    detector: MoveDetector,
    /// True once the window has been seen moving
    moving: bool,
    /// True if the zone modifier was held at some point while the window was moving
    modifier_pressed: bool,
    /// True if we made the window topmost (so we must undo it when the drag ends)
    made_topmost: bool,
}

static APP_HANDLE: Mutex<Option<AppHandle>> = Mutex::new(None);
static DRAG: Mutex<Option<DragState>> = Mutex::new(None);
static OVERLAY_SHOWING: Mutex<bool> = Mutex::new(false);
static OVERLAY_OPERATION_LOCK: Mutex<()> = Mutex::new(());
static OVERLAY: LazyLock<ZoneOverlay> = LazyLock::new(|| ZoneOverlay::new());
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn start_drag_detection(app_handle: &AppHandle) -> Result<(), String> {
    {
        let mut app_handle_guard = APP_HANDLE.lock().unwrap();
        *app_handle_guard = Some(app_handle.clone());
    }

    // Avoid starting drag detection more than once
    if RUNNING.load(Ordering::SeqCst) {
        return Ok(());
    }
    RUNNING.store(true, Ordering::SeqCst);

    // Create the mouse hook using willhook
    let hook = match mouse_hook() {
        Some(h) => h,
        None => return Err("Failed to create mouse hook".to_string()),
    };

    // Store the hook in an Arc so we can share it with the event loop thread
    let hook_arc = Arc::new(hook);
    let hook_for_thread = hook_arc.clone();

    let running_flag = Arc::new(AtomicBool::new(true));
    let running_for_thread = running_flag.clone();

    // Spawn a background thread to process mouse events
    thread::spawn(move || {
        event_loop(hook_for_thread, running_for_thread);
    });

    // Store the hook so it doesn't get dropped (which would unhook it)
    // We'll keep it alive by storing it in a static or ensuring the thread keeps it alive
    // Since the thread has the Arc, it will keep the hook alive
    std::mem::forget(hook_arc); // Keep the hook alive for the lifetime of the program

    Ok(())
}

fn event_loop(hook: Arc<willhook::Hook>, running: Arc<AtomicBool>) {
    // Sleep when idle to avoid burning CPU (busy-wait). 2–3 ms keeps drag responsive.
    const IDLE_SLEEP: Duration = Duration::from_millis(2);

    while running.load(Ordering::SeqCst) {
        let event = match hook.try_recv() {
            Ok(e) => e,
            Err(_) => {
                thread::sleep(IDLE_SLEEP);
                continue;
            }
        };

        let app_handle = match APP_HANDLE.lock().unwrap().as_ref() {
            Some(h) => h.clone(),
            None => continue,
        };

        // Coalesce move events: drain queued moves and only process the latest position,
        // so the overlay tracks the current cursor instead of a backlog of stale positions.
        let mut pending_non_move = None;
        let mut latest_move = None;

        if let InputEvent::Mouse(MouseEvent {
            event: MouseEventType::Move(MouseMoveEvent { point: Some(p), .. }),
            ..
        }) = event
        {
            latest_move = Some((p.x, p.y));
            while let Ok(next) = hook.try_recv() {
                if let InputEvent::Mouse(MouseEvent {
                    event: MouseEventType::Move(MouseMoveEvent { point: Some(p), .. }),
                    ..
                }) = next
                {
                    latest_move = Some((p.x, p.y));
                } else {
                    pending_non_move = Some(next);
                    break;
                }
            }
        } else {
            pending_non_move = Some(event);
        }

        if let Some((x, y)) = latest_move {
            handle_mouse_move(&app_handle, x, y);
        }
        if let Some(non_move) = pending_non_move {
            if let InputEvent::Mouse(mouse_event) = non_move {
                handle_mouse_event(mouse_event);
            }
        }
    }
}

fn handle_mouse_event(mouse_event: MouseEvent) {
    let app_handle_guard = APP_HANDLE.lock().unwrap();
    let app_handle = match app_handle_guard.as_ref() {
        Some(h) => h.clone(),
        None => return,
    };
    drop(app_handle_guard);

    // Match on the mouse event type
    match mouse_event.event {
        MouseEventType::Press(MousePressEvent { pressed, button }) => {
          if button != MouseButton::Left(MouseClick::SingleClick) {
            return;
          }

          let mut point = POINT { x: 0, y: 0 };
          let _ = unsafe { GetCursorPos(&mut point) };
          let x = point.x;
          let y = point.y;

          match pressed {
            MouseButtonPress::Down => {
              handle_left_button_down(x, y);
            }
            MouseButtonPress::Up => {
              handle_left_button_up(&app_handle, x, y);
            }
            _ => {
              // Ignore other mouse button press events
            }
          }
        }
        MouseEventType::Move(MouseMoveEvent { point }) => {
            if let Some(point) = point {
                handle_mouse_move(&app_handle, point.x, point.y);
            }
        },
        _ => {
            // Ignore other mouse events
        }
    }
}

/// Gets a window's rect in screen coordinates
fn get_window_rect(hwnd: HWND) -> Option<WindowRect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(WindowRect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    })
}

/// Whether the window is already "always on top"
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
    let insert_after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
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

fn handle_left_button_down(x: i32, y: i32) {
    // Get the window under the mouse cursor. WindowFromPoint returns the deepest child
    // window (a button, a text field, ...), but only top-level windows can be snapped.
    let hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
    if hwnd.0.is_null() {
        return;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let hwnd = if root.0.is_null() { hwnd } else { root };

    let Some(start_rect) = get_window_rect(hwnd) else {
        return;
    };

    // Only start tracking here. Nothing happens to the window, or to the overlay,
    // until the window is actually being moved: a click is not a drag.
    *DRAG.lock().unwrap() = Some(DragState {
        hwnd: hwnd.0 as isize,
        start_rect,
        detector: MoveDetector::new(Some(start_rect)),
        moving: false,
        modifier_pressed: false,
        made_topmost: false,
    });

    *OVERLAY_SHOWING.lock().unwrap() = false;
}

fn handle_mouse_move(app_handle: &AppHandle, x: i32, y: i32) {
    let hwnd = {
        let mut drag_guard = DRAG.lock().unwrap();
        let Some(drag) = drag_guard.as_mut() else {
            return;
        };
        let hwnd = HWND(drag.hwnd as *mut _);

        if !drag.moving {
            match get_window_rect(hwnd) {
                Some(rect) if drag.detector.observe(rect) => drag.moving = true,
                _ => return,
            }
        }
        hwnd
    };

    // Update overlay with mouse position
    let _ = OVERLAY.update_mouse_position(x, y);

    let modifier_pressed = check_and_update_modifier_state(app_handle, hwnd);

    if modifier_pressed {
        // Keep the dragged window above the overlay while the overlay may be showing
        let mut drag_guard = DRAG.lock().unwrap();
        if let Some(drag) = drag_guard.as_mut() {
            if !drag.made_topmost && !is_topmost(hwnd) {
                drag.made_topmost = true;
            }
            set_topmost(hwnd, true);
        }
    }
}

fn handle_left_button_up(app_handle: &AppHandle, x: i32, y: i32) {
    // End the drag first, so overlay threads that are still queued see it has ended
    let Some(drag) = DRAG.lock().unwrap().take() else {
        return;
    };
    let hwnd = HWND(drag.hwnd as *mut _);

    // Hide overlay (spawn thread to avoid blocking)
    thread::spawn(move || {
        let _operation_lock = OVERLAY_OPERATION_LOCK.lock().unwrap();
        let _ = OVERLAY.hide();
        let mut showing = OVERLAY_SHOWING.lock().unwrap();
        *showing = false;
    });

    // Only undo "always on top" if we were the ones who set it
    if drag.made_topmost {
        set_topmost(hwnd, false);
    }

    // Only snap if modifier was pressed at some point during the drag, or is held now
    // (with "show window contents while dragging" turned off, the window only moves
    // when the button is released, so we can't see the drag before this point)
    if !drag.modifier_pressed && !is_modifier_pressed(app_handle) {
        return;
    }

    println!("Dropping window at mouse position: ({}, {})", x, y);

    // Store HWND value as isize for thread safety
    let hwnd_value = drag.hwnd;
    let was_moving = drag.moving;
    let start_rect = drag.start_rect;

    // Let Windows process the button up event normally,
    // then handle the drop asynchronously after Windows has finished
    let app_handle_clone = app_handle.clone();
    thread::spawn(move || {
        // Wait for Windows to finish processing the drag operation
        thread::sleep(std::time::Duration::from_millis(10));
        // Reconstruct HWND from the stored value
        let hwnd = HWND(hwnd_value as *mut _);

        // Without a window move this was a click (or a drag inside the window): don't snap
        if !was_moving {
            let moved = get_window_rect(hwnd)
                .map(|rect| MoveDetector::new(Some(start_rect)).observe(rect))
                .unwrap_or(false);
            if !moved {
                return;
            }
        }

        if let Err(e) = handle_drop(&app_handle_clone, hwnd, x, y) {
            eprintln!("Failed to handle drop: {}", e);
        }
    });
}

/// Whether the configured zone modifier key is held right now
fn is_modifier_pressed(app_handle: &AppHandle) -> bool {
    let settings_store = match SettingsStore::new(app_handle) {
        Ok(s) => s,
        Err(_) => return false,
    };

    let modifier_key = match settings_store.get_zone_drag_modifier_key() {
        Ok(Some(key)) => key,
        _ => return false,
    };

    match modifier_key.as_str() {
        "control" => unsafe { GetAsyncKeyState(0x11) & 0x8000u16 as i16 != 0 }, // VK_CONTROL
        "alt" => unsafe { GetAsyncKeyState(0x12) & 0x8000u16 as i16 != 0 },     // VK_MENU
        "shift" => unsafe { GetAsyncKeyState(0x10) & 0x8000u16 as i16 != 0 },    // VK_SHIFT
        "super" => unsafe { GetAsyncKeyState(0x5B) & 0x8000u16 as i16 != 0 },   // VK_LWIN
        _ => false,
    }
}

/// Records whether the modifier is held during the drag, and shows or hides the
/// overlay accordingly. Returns whether the modifier is held.
fn check_and_update_modifier_state(app_handle: &AppHandle, hwnd: HWND) -> bool {
    let modifier_pressed = is_modifier_pressed(app_handle);

    // Update the flag if modifier is pressed (fast operation)
    if modifier_pressed {
        if let Some(drag) = DRAG.lock().unwrap().as_mut() {
            drag.modifier_pressed = true;
        }
    }

    // Spawn thread for expensive overlay operations so we can return quickly
    let app_handle_clone = app_handle.clone();
    let hwnd_value = hwnd.0 as isize; // Store HWND as isize for thread safety

    thread::spawn(move || {
        // Reconstruct HWND from stored value
        let hwnd = HWND(hwnd_value as *mut _);

        // Serialize overlay operations to prevent race conditions
        let _operation_lock = OVERLAY_OPERATION_LOCK.lock().unwrap();

        // Check overlay state inside thread to get most up-to-date value
        let overlay_showing = {
            let showing = OVERLAY_SHOWING.lock().unwrap();
            *showing
        };

        // If no modifier, handle it here, potentially hiding the overlay
        if !modifier_pressed {
            if overlay_showing {
                let _ = OVERLAY.hide();
                let mut showing = OVERLAY_SHOWING.lock().unwrap();
                *showing = false;
            }
            return;
        }

        // Else, if the overlay is showing, just return
        if overlay_showing {
            return;
        }

        // The drag may have ended while this thread was waiting for the lock
        if DRAG.lock().unwrap().is_none() {
            return;
        }

        // Respect setting: don't show overlay if user disabled visual indicators
        let settings_store = match SettingsStore::new(&app_handle_clone) {
            Ok(s) => s,
            Err(_) => return,
        };
        if match settings_store.get_show_zone_drag_overlay() {
            Ok(show) => !show,
            _ => false,
        } {
            return;
        }

        // Get active zone layout, or return if not found
        let active_layout_id = match zone_layouts::get_active_zone_layout_id(app_handle_clone.clone()) {
            Ok(Some(id)) => id,
            _ => return,
        };

        // Get zone layout, or return if not found
        let layout = match zone_layouts::get_zone_layout(app_handle_clone.clone(), active_layout_id) {
            Ok(Some(l)) => l,
            _ => return,
        };

        let screen = match get_screen_dimensions_for_window(hwnd) {
            Ok(s) => s,
            _ => return,
        };

        if OVERLAY.show(&app_handle_clone, &layout, screen).is_ok() {
            let mut showing = OVERLAY_SHOWING.lock().unwrap();
            *showing = true;
        }
    });

    modifier_pressed
}

fn handle_drop(app_handle: &AppHandle, hwnd: HWND, x: i32, y: i32) -> Result<(), String> {
    // Get active zone layout
    let active_layout_id = match zone_layouts::get_active_zone_layout_id(app_handle.clone()) {
        Ok(Some(id)) => id,
        _ => return Err("No active zone layout".to_string()),
    };

    let layout = match zone_layouts::get_zone_layout(app_handle.clone(), active_layout_id) {
        Ok(Some(l)) => l,
        _ => return Err("Failed to get zone layout".to_string()),
    };

    // Get screen dimensions
    let screen = get_screen_dimensions_for_window(hwnd)?;

    // Find zone at drop position
    let zone = layout.get_zone_at_position(x, y, screen);
    if let Some(zone) = zone {
        // Snap window to zone using the specific window handle we tracked during drag
        let action = LayoutAction::ApplyZone(zone.number);
        snap_window_with_handle(action, Some(app_handle.clone()), hwnd)?;
    }

    Ok(())
}
