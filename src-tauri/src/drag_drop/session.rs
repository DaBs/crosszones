//! What happens between pressing and releasing the left mouse button, shared by every
//! platform. The platform modules only feed it input events.

use tauri::AppHandle;

use crate::drag_drop::move_detection::{moved_between, MoveDetector};
use crate::drag_drop::overlay;
use crate::platform::Platform;
use crate::snapping::action::LayoutAction;
use crate::snapping::snap;
use crate::snapping::window_rect::WindowRect;
use crate::store::settings::SettingsStore;
use crate::store::zone_layouts;

/// One press of the left mouse button, from button down to button up
pub struct DragSession<P: Platform> {
    /// The window that may be dragged
    window: P::Window,
    /// The window's rect when tracking started
    start_rect: Option<WindowRect>,
    /// Detects whether the window is actually being moved
    detector: MoveDetector,
    /// True once the window has been seen moving
    moving: bool,
    /// True if the zone modifier was held at some point during the drag
    modifier_pressed: bool,
    /// True if keeping the window above the overlay must be undone when the drag ends
    kept_above: bool,
    /// The zone modifier key setting, read once when the drag starts. Without one,
    /// drag-and-drop to zones is turned off.
    modifier_key: Option<String>,
}

/// The configured zone modifier key, if any
pub fn modifier_key_setting(app_handle: &AppHandle) -> Option<String> {
    SettingsStore::new(app_handle)
        .get_zone_drag_modifier_key()
        .ok()
        .flatten()
}

impl<P: Platform> DragSession<P> {
    /// Starts tracking a window. Nothing happens to the window, or to the overlay, until
    /// the window is actually being moved: a click is not a drag.
    pub fn start(window: P::Window, modifier_key: Option<String>) -> Self {
        let start_rect = P::window_rect(&window).ok();
        Self {
            window,
            start_rect,
            detector: MoveDetector::new(start_rect),
            moving: false,
            modifier_pressed: false,
            kept_above: false,
            modifier_key,
        }
    }

    pub fn modifier_key(&self) -> Option<&str> {
        self.modifier_key.as_deref()
    }

    /// Checks whether the window has started moving. Returns true while the window is
    /// being moved and zones are turned on.
    ///
    /// `frontmost` is the frontmost window on platforms that track it instead of the
    /// window under the cursor: clicking a window of another application activates it,
    /// so the frontmost window can change just after the button was pressed.
    pub fn update(&mut self, frontmost: Option<P::Window>, modifier_held: bool) -> bool {
        if self.modifier_key.is_none() {
            return false;
        }

        // Remember the modifier even before the window is seen moving: if the window is
        // only moved when the button is released (Windows without "show window contents
        // while dragging"), the user may let go of the modifier first
        if modifier_held {
            self.modifier_pressed = true;
        }

        if !self.moving {
            if let Some(frontmost) = frontmost {
                if frontmost != self.window {
                    *self = Self::start(frontmost, self.modifier_key.take());
                    self.modifier_pressed = modifier_held;
                    return false;
                }
            }
            match P::window_rect(&self.window) {
                Ok(rect) if self.detector.observe(rect) => self.moving = true,
                _ => return false,
            }
        }
        true
    }

    /// Shows or hides the overlay for the current modifier state, and keeps the window
    /// above the overlay while it is shown. Call while [`DragSession::update`] returns true.
    pub fn update_overlay(&mut self, app_handle: &AppHandle, modifier_held: bool) {
        if !modifier_held {
            overlay::request_hide();
            return;
        }
        self.modifier_pressed = true;

        if !overlay::is_show_requested() {
            if let Ok(monitor) = P::monitor_for_window(&self.window) {
                overlay::request_show(app_handle, monitor);
            }
        }
        if P::keep_above_overlay(&self.window) {
            self.kept_above = true;
        }
    }

    /// Ends the drag. Returns the drop to handle if the window should snap to a zone.
    pub fn finish(self, modifier_held: bool) -> Option<PendingDrop<P>> {
        if self.kept_above {
            P::release_above_overlay(&self.window);
        }
        self.modifier_key.as_ref()?;
        if !self.modifier_pressed && !modifier_held {
            return None;
        }
        Some(PendingDrop {
            window: self.window,
            start_rect: self.start_rect,
            detector: self.detector,
            moving: self.moving,
        })
    }

    /// Whether the window has been seen moving
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn is_moving(&self) -> bool {
        self.moving
    }
}

/// A window that was released with the zone modifier held
pub struct PendingDrop<P: Platform> {
    window: P::Window,
    start_rect: Option<WindowRect>,
    detector: MoveDetector,
    moving: bool,
}

impl<P: Platform> PendingDrop<P> {
    /// Snaps the window to the zone under the cursor, unless it turns out the window
    /// wasn't moved (a click, or a drag inside the window).
    ///
    /// Call shortly after the button was released: with "show window contents while
    /// dragging" turned off, Windows only moves the window then.
    pub fn complete(mut self, app_handle: &AppHandle, x: i32, y: i32) -> Result<(), String> {
        if !self.moving {
            // The window may have been restored to another size since it was last
            // seen, so also compare it with where it started
            let moved = match (P::window_rect(&self.window), self.start_rect) {
                (Ok(rect), Some(start)) => self.detector.observe(rect) || moved_between(start, rect),
                _ => false,
            };
            if !moved {
                return Ok(());
            }
        }
        drop_on_zone::<P>(app_handle, &self.window, x, y)
    }
}

/// Snaps a window to the zone of the active layout at a point on its monitor
fn drop_on_zone<P: Platform>(
    app_handle: &AppHandle,
    window: &P::Window,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let layout = zone_layouts::active_zone_layout(app_handle)?.ok_or("No active zone layout")?;
    let monitor = P::monitor_for_window(window)?;

    if let Some(zone) = layout.get_zone_at_position(x, y, monitor.work_area) {
        let action = LayoutAction::ApplyZone {
            zone_number: zone.number,
        };
        snap::<P>(action, Some(app_handle), window)?;
    }
    Ok(())
}
