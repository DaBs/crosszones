//! Feeds global mouse events from a low-level mouse hook into the drag session

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use tauri::AppHandle;
use willhook::{
    mouse_hook, InputEvent, MouseButton, MouseButtonPress, MouseClick, MouseEvent, MouseEventType,
    MouseMoveEvent, MousePressEvent,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::drag_drop::overlay;
use crate::drag_drop::session::{modifier_key_setting, DragSession};
use crate::platform::windows::Hwnd;
use crate::platform::Windows;

static DRAG: Mutex<Option<DragSession<Windows>>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn start_drag_detection(app_handle: &AppHandle) -> Result<(), String> {
    // Avoid starting drag detection more than once
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    let Some(hook) = mouse_hook() else {
        RUNNING.store(false, Ordering::SeqCst);
        return Err("Failed to create mouse hook".to_string());
    };

    let app_handle = app_handle.clone();
    // The thread owns the hook, which stays installed for as long as the thread runs:
    // for the lifetime of the application
    thread::spawn(move || event_loop(hook, app_handle));

    Ok(())
}

fn is_move(event: &InputEvent) -> Option<(i32, i32)> {
    match event {
        InputEvent::Mouse(MouseEvent {
            event: MouseEventType::Move(MouseMoveEvent { point: Some(p) }),
            ..
        }) => Some((p.x, p.y)),
        _ => None,
    }
}

fn event_loop(hook: willhook::Hook, app_handle: AppHandle) {
    // Blocks until there is an event, so the thread uses no CPU while the mouse is idle
    while let Ok(event) = hook.recv() {
        // Coalesce queued moves and only handle the latest position, so the overlay
        // tracks the cursor instead of a backlog of stale positions
        let mut latest_move = is_move(&event);
        let mut other = if latest_move.is_some() {
            None
        } else {
            Some(event)
        };
        if latest_move.is_some() {
            while let Ok(next) = hook.try_recv() {
                match is_move(&next) {
                    Some(position) => latest_move = Some(position),
                    None => {
                        other = Some(next);
                        break;
                    }
                }
            }
        }

        if let Some((x, y)) = latest_move {
            handle_mouse_move(&app_handle, x, y);
        }
        if let Some(InputEvent::Mouse(MouseEvent {
            event: MouseEventType::Press(MousePressEvent { pressed, button }),
            ..
        })) = other
        {
            if button != MouseButton::Left(MouseClick::SingleClick) {
                continue;
            }
            let mut point = POINT::default();
            let _ = unsafe { GetCursorPos(&mut point) };
            match pressed {
                MouseButtonPress::Down => handle_left_button_down(&app_handle, point.x, point.y),
                MouseButtonPress::Up => handle_left_button_up(&app_handle, point.x, point.y),
                _ => {}
            }
        }
    }
}

/// Whether the given zone modifier key is held right now
fn is_modifier_pressed(modifier_key: &str) -> bool {
    let held = |key: i32| unsafe { GetAsyncKeyState(key) } as u16 & 0x8000 != 0;
    match modifier_key {
        "control" => held(0x11),             // VK_CONTROL
        "alt" => held(0x12),                 // VK_MENU
        "shift" => held(0x10),               // VK_SHIFT
        "super" => held(0x5B) || held(0x5C), // VK_LWIN, VK_RWIN
        _ => false,
    }
}

fn handle_left_button_down(app_handle: &AppHandle, x: i32, y: i32) {
    let Some(window) = Hwnd::at_point(x, y) else {
        return;
    };
    *DRAG.lock().unwrap() = Some(DragSession::start(window, modifier_key_setting(app_handle)));
}

fn handle_mouse_move(app_handle: &AppHandle, x: i32, y: i32) {
    let mut drag = DRAG.lock().unwrap();
    let Some(session) = drag.as_mut() else {
        return;
    };
    let modifier_held = session.modifier_key().is_some_and(is_modifier_pressed);
    if !session.update(None, modifier_held) {
        return;
    }
    overlay::update_mouse_position(x, y);
    session.update_overlay(app_handle, modifier_held);
}

fn handle_left_button_up(app_handle: &AppHandle, x: i32, y: i32) {
    let Some(session) = DRAG.lock().unwrap().take() else {
        return;
    };
    overlay::end_drag();

    let modifier_held = session.modifier_key().is_some_and(is_modifier_pressed);
    let Some(drop) = session.finish(modifier_held) else {
        return;
    };

    // Let Windows finish the move (with "show window contents while dragging" turned
    // off it only happens now) before looking at the window
    let app_handle = app_handle.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        if let Err(e) = drop.complete(&app_handle, x, y) {
            log::warn!("Failed to snap the dropped window: {}", e);
        }
    });
}
