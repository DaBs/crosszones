//! The operating system's windows and monitors, behind one interface.
//!
//! Everything else (snapping, drag-and-drop, the zone editor and overlay) is written
//! against [`Platform`], so supporting another operating system means implementing it.
//!
//! All rects are in the platform's desktop coordinates: physical pixels on Windows,
//! points with a top-left origin on macOS (the accessibility API's coordinates).

use crate::snapping::geometry::ScreenDimensions;
use crate::snapping::window_rect::WindowRect;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "linux")]
pub use linux::Linux as Native;
#[cfg(target_os = "macos")]
pub use macos::MacOs;
#[cfg(target_os = "macos")]
pub use macos::MacOs as Native;
#[cfg(target_os = "windows")]
pub use windows::Windows;
#[cfg(target_os = "windows")]
pub use windows::Windows as Native;

/// A connected monitor
#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// Identifies the monitor for as long as it is connected, independent of the order
    /// monitors are listed in. Only contains characters allowed in window labels.
    pub id: String,
    /// The whole monitor
    pub bounds: ScreenDimensions,
    /// The part of the monitor windows are placed in: without the taskbar, the menu bar
    /// or the Dock. Zones are percentages of this area.
    pub work_area: ScreenDimensions,
}

pub trait Platform {
    /// A window of another application
    type Window: Clone + PartialEq;

    /// The window the user is working in
    fn frontmost_window() -> Result<Self::Window, String>;

    /// The visible frame of the window (without invisible resize borders)
    fn window_rect(window: &Self::Window) -> Result<WindowRect, String>;

    /// Moves and resizes the window so its visible frame is `rect`
    fn set_window_rect(window: &Self::Window, rect: WindowRect) -> Result<(), String>;

    /// Gets the window ready to be moved, for example by restoring a maximized window
    /// (which can't be moved otherwise). Called before its rect is read for a snap.
    fn prepare_to_snap(_window: &Self::Window) {}

    /// Identifies the window for as long as it exists
    fn window_id(window: &Self::Window) -> String;

    /// The connected monitors, the primary monitor first
    fn monitors() -> Vec<Monitor>;

    /// The monitor that shows most of the window
    fn monitor_for_window(window: &Self::Window) -> Result<Monitor, String> {
        let rect = Self::window_rect(window)?;
        monitor_for_rect(rect, &Self::monitors()).ok_or_else(|| "No monitors found".to_string())
    }

    /// Keeps the window above the zone overlay while it is dragged. Returns true if this
    /// changed something that [`Platform::release_above_overlay`] must undo.
    fn keep_above_overlay(window: &Self::Window) -> bool;

    /// Undoes [`Platform::keep_above_overlay`]
    fn release_above_overlay(_window: &Self::Window) {}
}

/// Turns a platform identifier into one that can be part of a window label
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn label_safe(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

fn overlap_area(a: WindowRect, b: ScreenDimensions) -> i64 {
    let width =
        (a.x as i64 + a.width as i64).min(b.x as i64 + b.width as i64) - (a.x.max(b.x) as i64);
    let height =
        (a.y as i64 + a.height as i64).min(b.y as i64 + b.height as i64) - (a.y.max(b.y) as i64);
    width.max(0) * height.max(0)
}

fn distance_to_center(a: WindowRect, b: ScreenDimensions) -> i64 {
    let dx = (a.x as i64 + a.width as i64 / 2) - (b.x as i64 + b.width as i64 / 2);
    let dy = (a.y as i64 + a.height as i64 / 2) - (b.y as i64 + b.height as i64 / 2);
    dx * dx + dy * dy
}

/// The monitor that shows most of `rect`, or the nearest one if it isn't on any
pub fn monitor_for_rect(rect: WindowRect, monitors: &[Monitor]) -> Option<Monitor> {
    let best_overlap = monitors
        .iter()
        .map(|monitor| (overlap_area(rect, monitor.bounds), monitor))
        .filter(|(area, _)| *area > 0)
        // max_by_key returns the last maximum; prefer the first (primary) on ties
        .rev()
        .max_by_key(|(area, _)| *area)
        .map(|(_, monitor)| monitor);

    best_overlap
        .or_else(|| {
            monitors
                .iter()
                .min_by_key(|monitor| distance_to_center(rect, monitor.bounds))
        })
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, width: i32, height: i32) -> ScreenDimensions {
        ScreenDimensions {
            x,
            y,
            width,
            height,
        }
    }

    fn monitor(id: &str, bounds: ScreenDimensions) -> Monitor {
        Monitor {
            id: id.to_string(),
            bounds,
            work_area: bounds,
        }
    }

    fn rect(x: i32, y: i32, width: i32, height: i32) -> WindowRect {
        WindowRect {
            x,
            y,
            width,
            height,
        }
    }

    fn monitors() -> Vec<Monitor> {
        vec![
            monitor("primary", screen(0, 0, 1920, 1080)),
            monitor("left", screen(-1920, 0, 1920, 1080)),
        ]
    }

    #[test]
    fn picks_the_monitor_showing_most_of_the_window() {
        let found = monitor_for_rect(rect(-300, 100, 800, 600), &monitors()).unwrap();
        assert_eq!(found.id, "primary");
        let found = monitor_for_rect(rect(-700, 100, 800, 600), &monitors()).unwrap();
        assert_eq!(found.id, "left");
    }

    #[test]
    fn prefers_the_primary_monitor_on_ties() {
        let found = monitor_for_rect(rect(-400, 100, 800, 600), &monitors()).unwrap();
        assert_eq!(found.id, "primary");
    }

    #[test]
    fn off_screen_windows_get_the_nearest_monitor() {
        let found = monitor_for_rect(rect(-5000, 100, 800, 600), &monitors()).unwrap();
        assert_eq!(found.id, "left");
        let found = monitor_for_rect(rect(3000, 3000, 800, 600), &monitors()).unwrap();
        assert_eq!(found.id, "primary");
        assert_eq!(monitor_for_rect(rect(0, 0, 10, 10), &[]), None);
    }

    #[test]
    fn labels_only_use_allowed_characters() {
        assert_eq!(label_safe(r"\\.\DISPLAY1"), "DISPLAY1");
        assert_eq!(label_safe("display-69733382"), "display-69733382");
    }
}
