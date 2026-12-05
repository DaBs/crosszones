use std::cell::RefCell;
use std::sync::{LazyLock, Mutex};
use std::thread;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::AppHandle;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri_plugin_user_input::{EventType, InputEvent, InputEventData, UserInputExt};
use monio::Key;
use accessibility::AXUIElement;
use crate::store::settings::SettingsStore;
use crate::store::zone_layouts;
use crate::snapping::action::LayoutAction;
use crate::snapping::macos::{get_window_rect, snap_window_with_element};
use crate::drag_drop::move_detection::MoveDetector;
use crate::drag_drop::overlay;
use crate::window::PRIMARY_WINDOW_NAME;
use crate::window::macos::{get_frontmost_window, get_screen_dimensions_for_window, raise_window};

/// State of the current left-button press, from button down to button up
struct DragState {
    /// The window being tracked. This is the frontmost window, which can change right
    /// after the button is pressed when the click activates another application.
    window: AXUIElement,
    /// Detects whether the tracked window is actually being moved
    detector: MoveDetector,
    /// True once the window has been seen moving
    moving: bool,
    /// True if the zone modifier was held at some point while the window was moving
    modifier_pressed: bool,
    /// The zone modifier key setting, read once when the drag starts
    modifier_key: Option<String>,
}

thread_local! {
    // Accessibility elements are not Send, and all input events are handled on the
    // main thread (see handle_event_on_main_thread), so the drag state lives there.
    static DRAG: RefCell<Option<DragState>> = const { RefCell::new(None) };
    static DROP_WINDOW: RefCell<Option<AXUIElement>> = const { RefCell::new(None) };
}

static APP_HANDLE: Mutex<Option<AppHandle>> = Mutex::new(None);
/// Whether the left button is held. Mirrors DRAG for the overlay threads.
static DRAGGING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static MODIFIER_STATE: LazyLock<Mutex<ModifierState>> = LazyLock::new(|| Mutex::new(ModifierState::default()));
static LAST_MOUSE_POS: Mutex<Option<(f64, f64)>> = Mutex::new(None);

#[derive(Default)]
struct ModifierState {
    control: bool,
    alt: bool,
    shift: bool,
    super_key: bool,
}

impl ModifierState {
    fn is_modifier_pressed(&self, modifier_key: &str) -> bool {
        match modifier_key {
            "control" => self.control,
            "alt" => self.alt,
            "shift" => self.shift,
            "super" => self.super_key,
            _ => false,
        }
    }
}

#[derive(PartialEq)]
enum UserInputEvent {
    ButtonDown(monio::Button),
    ButtonUp(monio::Button),
    MouseMove { x: f64, y: f64 },
    KeyPress(monio::Key),
    KeyRelease(monio::Key),
}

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

    let user_input = app_handle.user_input();
    let app_handle_clone = app_handle.clone();

    let channel = Channel::new(move |event: InvokeResponseBody| {
        // println!("Received event: {:?}", event);

        let json_event = match event {
            InvokeResponseBody::Json(event) => event,
            _ => {
                eprintln!("Received non-JSON event: {:?}", event);
                return Ok(());
            }
        };

        let event: InputEvent = match serde_json::from_str(&json_event) {
            Ok(event) => event,
            Err(err) => {
                eprintln!(
                    "Failed to deserialize user input event: {}. Payload: {}",
                    err, json_event
                );
                return Ok(());
            }
        };

        let user_input_event = match &event.data {
            InputEventData::Button(button) => {
                let button = *button;
                if event.event_type == EventType::ButtonPress {
                    Some(UserInputEvent::ButtonDown(button))
                } else if event.event_type == EventType::ButtonRelease {
                    Some(UserInputEvent::ButtonUp(button))
                } else {
                    None
                }
            }
            InputEventData::Position { x, y } => {
                let x = *x;
                let y = *y;
                Some(UserInputEvent::MouseMove { x, y })
            },
            InputEventData::Key(key) => {
                let key = *key;
                match event.event_type {
                    EventType::KeyPress => Some(UserInputEvent::KeyPress(key)),
                    EventType::KeyRelease => Some(UserInputEvent::KeyRelease(key)),
                    _ => None
                }
            }
            _ => None
        };

        if let Some(user_input_event) = user_input_event {
            let _ = app_handle_clone.run_on_main_thread(move || {
                handle_event_on_main_thread(user_input_event);
            });
        }

        Ok(())
    });

    let event_types = vec![
        EventType::MouseMove, EventType::MouseDragged, EventType::ButtonPress, EventType::ButtonRelease,
        EventType::KeyPress, EventType::KeyRelease,
    ];
    // Listen only on our primary window label so clicks in the app
    // are handled correctly and don't interfere with other apps.
    let window_labels = vec![PRIMARY_WINDOW_NAME.to_string()];
    user_input.set_window_labels(window_labels);
    user_input.set_event_types(event_types.into_iter().collect());
    user_input.start_listening(channel);

    Ok(())
}

fn get_app_handle() -> Option<AppHandle> {
    APP_HANDLE.lock().unwrap().clone()
}

fn handle_event_on_main_thread(event: UserInputEvent) {
    // Handle the event
    match event {
        UserInputEvent::MouseMove { x, y } => {
            let mut pos = LAST_MOUSE_POS.lock().unwrap();
            *pos = Some((x, y));
            drop(pos);
            handle_mouse_move(x, y);
        }
        UserInputEvent::ButtonDown(button) => {
            if button != monio::Button::Left {
                return;
            }
            handle_left_button_down();
        }
        UserInputEvent::ButtonUp(button) => {
            if button != monio::Button::Left {
                return;
            }
            handle_left_button_up();
        }
        UserInputEvent::KeyPress(key) => {
            set_modifier_state(key, true);
            update_overlay_for_modifier_change();
        }
        UserInputEvent::KeyRelease(key) => {
            set_modifier_state(key, false);
            update_overlay_for_modifier_change();
        }
    }
}

fn set_modifier_state(key: Key, pressed: bool) {
    let mut state = MODIFIER_STATE.lock().unwrap();
    match key {
        Key::ControlLeft | Key::ControlRight => state.control = pressed,
        Key::AltLeft | Key::AltRight => state.alt = pressed,
        Key::ShiftLeft | Key::ShiftRight => state.shift = pressed,
        Key::MetaLeft | Key::MetaRight => state.super_key = pressed,
        _ => {}
    }
}

/// When a modifier changes while a window is being moved, show or hide the overlay
fn update_overlay_for_modifier_change() {
    let Some((window, modifier_key)) = moving_window() else {
        return;
    };
    if let Some(app_handle) = get_app_handle() {
        update_modifier_state(&app_handle, &window, &modifier_key);
    }
}

/// The window being dragged, once it has been seen moving, and the zone modifier key
fn moving_window() -> Option<(AXUIElement, String)> {
    DRAG.with(|drag| {
        let drag = drag.borrow();
        let drag = drag.as_ref().filter(|drag| drag.moving)?;
        Some((drag.window.clone(), drag.modifier_key.clone()?))
    })
}

fn get_current_mouse_position() -> Option<(f64, f64)> {
    // Use the stored mouse position
    let pos = LAST_MOUSE_POS.lock().unwrap();
    if let Some((x, y)) = *pos {
        Some((x, y))
    } else {
        None
    }
}

fn handle_left_button_down() {
    // Get the frontmost window (similar to how Windows gets window at point)
    // This function is already called on the main thread via handle_event_on_main_thread
    let window = match get_frontmost_window() {
        Ok(w) => w,
        Err(_) => return,
    };
    let start_rect = get_window_rect(&window).ok();
    let modifier_key = get_app_handle().and_then(|app_handle| get_modifier_key(&app_handle));

    // Only start tracking here. Nothing happens to the window, or to the overlay,
    // until the window is actually being moved: a click is not a drag.
    DRAG.with(|drag| {
        *drag.borrow_mut() = Some(DragState {
            window,
            detector: MoveDetector::new(start_rect),
            moving: false,
            modifier_pressed: false,
            modifier_key,
        });
    });
    DRAGGING.store(true, Ordering::SeqCst);
}

/// Checks whether the tracked window has started moving. Returns the window, and the
/// zone modifier key, once it is.
fn detect_window_move() -> Option<(AXUIElement, String)> {
    DRAG.with(|drag| {
        let mut drag = drag.borrow_mut();
        let drag = drag.as_mut()?;
        // Without a modifier key configured, drag-and-drop to zones is turned off
        let modifier_key = drag.modifier_key.clone()?;

        if !drag.moving {
            // Clicking a window of another application activates it, so the frontmost
            // window can change after the button was pressed. Track the new one.
            let frontmost = get_frontmost_window().ok()?;
            if frontmost != drag.window {
                drag.detector = MoveDetector::new(get_window_rect(&frontmost).ok());
                drag.window = frontmost;
                return None;
            }

            let rect = get_window_rect(&drag.window).ok()?;
            if !drag.detector.observe(rect) {
                return None;
            }
            drag.moving = true;
        }

        Some((drag.window.clone(), modifier_key))
    })
}

fn handle_mouse_move(x: f64, y: f64) {
    if !DRAGGING.load(Ordering::SeqCst) {
        return;
    }

    // This function is already called on the main thread via handle_event_on_main_thread
    let Some((window, modifier_key)) = detect_window_move() else {
        return;
    };

    // Update overlay with mouse position for hover effects
    overlay::update_mouse_position(x as i32, y as i32);

    if let Some(app_handle) = get_app_handle() {
        if update_modifier_state(&app_handle, &window, &modifier_key) {
            // Keep dragged window above overlay during drag
            let _ = raise_window(&window);
        }
    }
}

fn handle_left_button_up() {
    // End the drag first, so overlay threads that are still queued see it has ended
    if !DRAGGING.swap(false, Ordering::SeqCst) {
        return;
    }
    let drag = DRAG.with(|drag| drag.borrow_mut().take());

    overlay::end_drag();

    let Some(drag) = drag else {
        return;
    };

    // Without a window move this was a click (or a drag inside the window): don't snap
    if !drag.moving {
        return;
    }

    let Some(app_handle) = get_app_handle() else {
        return;
    };

    // Only snap if modifier was pressed at some point during the drag, or is held now
    let Some(modifier_key) = drag.modifier_key.as_deref() else {
        return;
    };
    if !drag.modifier_pressed && !is_modifier_pressed(modifier_key) {
        return;
    }

    // Get current mouse position
    let (x, y) = get_current_mouse_position().unwrap_or((0.0, 0.0));

    // Handle the drop after the current event has been processed. Accessibility elements
    // can't be moved across threads, but the dispatched closure runs on this (main)
    // thread, so the window is handed over through a thread local.
    DROP_WINDOW.with(|w| *w.borrow_mut() = Some(drag.window));
    let app_handle_clone = app_handle.clone();
    if let Err(e) = app_handle.run_on_main_thread(move || {
        thread::sleep(std::time::Duration::from_millis(10));
        let Some(drop_window) = DROP_WINDOW.with(|w| w.borrow_mut().take()) else {
            return;
        };
        if let Err(e) = handle_drop(&app_handle_clone, &drop_window, x as i32, y as i32) {
            eprintln!("Failed to handle drop: {}", e);
        }
    }) {
        eprintln!("Failed to dispatch drop handler to main thread: {}", e);
    }
}

/// The configured zone modifier key, if any
fn get_modifier_key(app_handle: &AppHandle) -> Option<String> {
    SettingsStore::new(app_handle)
        .ok()?
        .get_zone_drag_modifier_key()
        .ok()
        .flatten()
}

/// Whether the given zone modifier key is held right now
fn is_modifier_pressed(modifier_key: &str) -> bool {
    MODIFIER_STATE.lock().unwrap().is_modifier_pressed(modifier_key)
}

/// Records whether the modifier is held during the drag, and shows or hides the
/// overlay accordingly. Returns whether the modifier is held. Must be called on the
/// main thread.
fn update_modifier_state(app_handle: &AppHandle, window: &AXUIElement, modifier_key: &str) -> bool {
    let modifier_pressed = is_modifier_pressed(modifier_key);

    if !modifier_pressed {
        overlay::request_hide();
        return false;
    }

    DRAG.with(|drag| {
        if let Some(drag) = drag.borrow_mut().as_mut() {
            drag.modifier_pressed = true;
        }
    });

    // Look up the window's screen here, on the main thread, as accessibility elements
    // can't be used from other threads
    if !overlay::is_show_requested() {
        if let Ok(screen) = get_screen_dimensions_for_window(window) {
            overlay::request_show(app_handle, screen);
        }
    }

    true
}

fn handle_drop(app_handle: &AppHandle, window: &AXUIElement, x: i32, y: i32) -> Result<(), String> {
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
    let screen = get_screen_dimensions_for_window(window)?;

    // Find zone at drop position
    let zone = layout.get_zone_at_position(x, y, screen);
    if let Some(zone) = zone {
        // Snap window to zone using the specific window element we tracked during drag
        let action = LayoutAction::ApplyZone { zone_number: zone.number };
        snap_window_with_element(action, Some(app_handle.clone()), window)?;
    }

    Ok(())
}
