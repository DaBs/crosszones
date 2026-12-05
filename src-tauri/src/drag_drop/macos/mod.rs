//! Feeds global input events from the user input plugin into the drag session.
//!
//! Accessibility elements can't be used from other threads, so every event is handled
//! on the main thread and the session lives in a thread local there.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use monio::{Button, Key};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::AppHandle;
use tauri_plugin_user_input::{EventType, InputEvent, InputEventData, UserInputExt};

use crate::drag_drop::overlay;
use crate::drag_drop::session::{modifier_key_setting, DragSession, PendingDrop};
use crate::platform::{MacOs, Platform};
use crate::window::PRIMARY_WINDOW_NAME;

thread_local! {
    static DRAG: RefCell<Option<DragSession<MacOs>>> = const { RefCell::new(None) };
    static PENDING_DROP: RefCell<Option<PendingDrop<MacOs>>> = const { RefCell::new(None) };
    static MODIFIERS: RefCell<ModifierState> = RefCell::new(ModifierState::default());
    static LAST_MOUSE_POS: RefCell<Option<(f64, f64)>> = const { RefCell::new(None) };
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static APP_HANDLE: Mutex<Option<AppHandle>> = Mutex::new(None);

#[derive(Default)]
struct ModifierState {
    control: bool,
    alt: bool,
    shift: bool,
    super_key: bool,
}

impl ModifierState {
    fn is_pressed(&self, modifier_key: &str) -> bool {
        match modifier_key {
            "control" => self.control,
            "alt" => self.alt,
            "shift" => self.shift,
            "super" => self.super_key,
            _ => false,
        }
    }

    fn set(&mut self, key: Key, pressed: bool) {
        match key {
            Key::ControlLeft | Key::ControlRight => self.control = pressed,
            Key::AltLeft | Key::AltRight => self.alt = pressed,
            Key::ShiftLeft | Key::ShiftRight => self.shift = pressed,
            Key::MetaLeft | Key::MetaRight => self.super_key = pressed,
            _ => {}
        }
    }
}

enum UserInputEvent {
    ButtonDown,
    ButtonUp,
    MouseMove { x: f64, y: f64 },
    Key { key: Key, pressed: bool },
}

fn to_user_input_event(event: &InputEvent) -> Option<UserInputEvent> {
    match (&event.data, &event.event_type) {
        (InputEventData::Button(Button::Left), EventType::ButtonPress) => {
            Some(UserInputEvent::ButtonDown)
        }
        (InputEventData::Button(Button::Left), EventType::ButtonRelease) => {
            Some(UserInputEvent::ButtonUp)
        }
        (InputEventData::Position { x, y }, _) => Some(UserInputEvent::MouseMove { x: *x, y: *y }),
        (InputEventData::Key(key), EventType::KeyPress) => Some(UserInputEvent::Key {
            key: *key,
            pressed: true,
        }),
        (InputEventData::Key(key), EventType::KeyRelease) => Some(UserInputEvent::Key {
            key: *key,
            pressed: false,
        }),
        _ => None,
    }
}

pub fn start_drag_detection(app_handle: &AppHandle) -> Result<(), String> {
    // Avoid starting drag detection more than once
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    *APP_HANDLE.lock().unwrap() = Some(app_handle.clone());

    let dispatcher = app_handle.clone();
    let channel = Channel::new(move |body: InvokeResponseBody| {
        let InvokeResponseBody::Json(json) = body else {
            log::warn!("Received a non-JSON input event");
            return Ok(());
        };
        let event: InputEvent = match serde_json::from_str(&json) {
            Ok(event) => event,
            Err(e) => {
                log::warn!("Failed to read input event {}: {}", json, e);
                return Ok(());
            }
        };
        if let Some(event) = to_user_input_event(&event) {
            let _ = dispatcher.run_on_main_thread(move || handle_event(event));
        }
        Ok(())
    });

    let user_input = app_handle.user_input();
    user_input
        .set_window_labels(vec![PRIMARY_WINDOW_NAME.to_string()])
        .map_err(|e| e.to_string())?;
    user_input
        .set_event_types(
            [
                EventType::MouseMove,
                EventType::MouseDragged,
                EventType::ButtonPress,
                EventType::ButtonRelease,
                EventType::KeyPress,
                EventType::KeyRelease,
            ]
            .into_iter()
            .collect(),
        )
        .map_err(|e| e.to_string())?;
    user_input
        .start_listening(channel)
        .map_err(|e| e.to_string())?;

    Ok(())
}

fn app_handle() -> Option<AppHandle> {
    APP_HANDLE.lock().unwrap().clone()
}

fn is_modifier_pressed(modifier_key: Option<&str>) -> bool {
    modifier_key.is_some_and(|key| MODIFIERS.with(|state| state.borrow().is_pressed(key)))
}

/// Runs on the main thread
fn handle_event(event: UserInputEvent) {
    let Some(app_handle) = app_handle() else {
        return;
    };
    match event {
        UserInputEvent::MouseMove { x, y } => {
            LAST_MOUSE_POS.with(|pos| *pos.borrow_mut() = Some((x, y)));
            handle_drag_update(&app_handle, true);
        }
        UserInputEvent::ButtonDown => handle_left_button_down(&app_handle),
        UserInputEvent::ButtonUp => handle_left_button_up(&app_handle),
        UserInputEvent::Key { key, pressed } => {
            MODIFIERS.with(|state| state.borrow_mut().set(key, pressed));
            // Show or hide the overlay right away, without waiting for the mouse to move
            handle_drag_update(&app_handle, false);
        }
    }
}

fn handle_left_button_down(app_handle: &AppHandle) {
    let Ok(window) = MacOs::frontmost_window() else {
        return;
    };
    let session = DragSession::start(window, modifier_key_setting(app_handle));
    DRAG.with(|drag| *drag.borrow_mut() = Some(session));
}

/// Updates the drag after the mouse moved, or a key was pressed or released
fn handle_drag_update(app_handle: &AppHandle, mouse_moved: bool) {
    DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        let Some(session) = drag.as_mut() else {
            return;
        };
        let modifier_held = is_modifier_pressed(session.modifier_key());

        let moving = if mouse_moved {
            session.update(MacOs::frontmost_window().ok(), modifier_held)
        } else {
            session.modifier_key().is_some() && session.is_moving()
        };
        if !moving {
            return;
        }

        if let Some((x, y)) = LAST_MOUSE_POS.with(|pos| *pos.borrow()) {
            overlay::update_mouse_position(x as i32, y as i32);
        }
        session.update_overlay(app_handle, modifier_held);
    });
}

fn handle_left_button_up(app_handle: &AppHandle) {
    let Some(session) = DRAG.with(|drag| drag.borrow_mut().take()) else {
        return;
    };
    overlay::end_drag();

    let modifier_held = is_modifier_pressed(session.modifier_key());
    let Some(drop) = session.finish(modifier_held) else {
        return;
    };
    let (x, y) = LAST_MOUSE_POS.with(|pos| *pos.borrow()).unwrap_or_default();

    // Handle the drop after the current event has been processed. The dispatched
    // closure runs on this (main) thread, so the window is handed over through a
    // thread local.
    PENDING_DROP.with(|pending| *pending.borrow_mut() = Some(drop));
    let app_handle_for_drop = app_handle.clone();
    let dispatched = app_handle.run_on_main_thread(move || {
        std::thread::sleep(Duration::from_millis(10));
        let Some(drop) = PENDING_DROP.with(|pending| pending.borrow_mut().take()) else {
            return;
        };
        if let Err(e) = drop.complete(&app_handle_for_drop, x as i32, y as i32) {
            log::warn!("Failed to snap the dropped window: {}", e);
        }
    });
    if let Err(e) = dispatched {
        log::warn!("Failed to dispatch the drop to the main thread: {}", e);
    }
}
