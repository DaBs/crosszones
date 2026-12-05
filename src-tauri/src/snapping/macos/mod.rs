use ::accessibility::{AXAttribute, AXUIElement};
use accessibility::value::AXValue;
use accessibility::AXUIElementAttributes;
use core_graphics_types::geometry::{CGPoint, CGSize};

use super::action::LayoutAction;
use super::common::calculate_window_rect;
use super::window_rect::WindowRect;
use super::window_state::record_applied_rect;
use core_foundation::base::{CFHash, TCFType};
use crate::window::macos::{get_frontmost_window, get_screen_dimensions_for_window};

// Function to snap a window according to the specified layout action
pub fn snap_window(
    action: LayoutAction,
    app_handle: Option<tauri::AppHandle>,
) -> Result<(), String> {
    // Get the frontmost window
    let window = get_frontmost_window()?;
    snap_window_with_element(action, app_handle, &window)
}

/// A stable identifier for a window, used to remember its state between snaps.
///
/// Elements obtained separately for the same window are equal (CFEqual), and equal
/// elements have the same hash, so the owning process and the element's hash identify it.
fn window_id(window: &AXUIElement) -> String {
    let mut pid = 0;
    unsafe {
        accessibility_sys::AXUIElementGetPid(window.as_concrete_TypeRef(), &mut pid);
    }
    let hash = unsafe { CFHash(window.as_CFTypeRef()) };
    format!("{}-{}", pid, hash)
}

// Helper function to get window rectangle
pub(crate) fn get_window_rect(window: &AXUIElement) -> Result<WindowRect, String> {
    let size = window
        .attribute(&AXAttribute::size())
        .map_err(|e| e.to_string())?
        .value()
        .map_err(|e| e.to_string())?;
    let position = window
        .attribute(&AXAttribute::position())
        .map_err(|e| e.to_string())?
        .value()
        .map_err(|e| e.to_string())?;

    Ok(WindowRect {
        x: position.x as i32,
        y: position.y as i32,
        width: size.width as i32,
        height: size.height as i32,
    })
}

// Helper function to set window rectangle
fn set_window_rect(window: &AXUIElement, rect: WindowRect) -> Result<(), String> {
    let position =
        AXValue::new(&CGPoint::new(rect.x as f64, rect.y as f64)).map_err(|e| e.to_string())?;

    let size = AXValue::new(&CGSize::new(rect.width as f64, rect.height as f64))
        .map_err(|e| e.to_string())?;

    window
        .set_attribute(&AXAttribute::position(), position)
        .map_err(|e| e.to_string())?;
    window
        .set_attribute(&AXAttribute::size(), size)
        .map_err(|e| e.to_string())?;
    Ok(())
}

// Public function to snap a specific window by element
// This is used by drag-drop where we know the exact window element
pub fn snap_window_with_element(
    action: LayoutAction,
    app_handle: Option<tauri::AppHandle>,
    window: &AXUIElement,
) -> Result<(), String> {
    // Get the current window position and size
    let current_rect = get_window_rect(window)?;

    // Get screen dimensions
    let screen_dimensions = get_screen_dimensions_for_window(window)?;

    let window_id = window_id(window);

    // Calculate new position and size based on the action
    let new_rect = calculate_window_rect(
        &window_id,
        action,
        screen_dimensions,
        Some(current_rect),
        app_handle.as_ref(),
    );

    // Apply the new position and size
    set_window_rect(window, new_rect)?;

    // Remember where the window actually ended up (applications may adjust the size),
    // so a later snap can tell whether the user moved the window in between
    if let Ok(applied) = get_window_rect(window) {
        record_applied_rect(&window_id, applied);
    }

    Ok(())
}

// Helper function to get all visible windows
pub fn get_visible_windows() -> Vec<AXUIElement> {
    // TODO: Implement
    AXUIElement::system_wide()
        .windows()
        .map_err(|e| e.to_string())
        .unwrap()
        .iter()
        .map(|window| window.clone())
        .collect()
}
