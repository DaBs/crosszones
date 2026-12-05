use std::collections::HashMap;

use accessibility::value::AXValue;
use accessibility::{AXAttribute, AXUIElement, AXUIElementActions, AXUIElementAttributes};
use core_foundation::base::{CFHash, TCFType};
use core_graphics_types::geometry::{CGPoint, CGSize};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_core_graphics::{CGDirectDisplayID, CGDisplayBounds, CGGetActiveDisplayList};
use objc2_foundation::NSRect;

use super::{Monitor, Platform};
use crate::snapping::geometry::ScreenDimensions;
use crate::snapping::window_rect::WindowRect;

pub struct MacOs;

/// Converts a Cocoa screen rect (origin at the bottom-left of the primary screen, y up)
/// to the accessibility API's coordinates (origin at the top-left of the primary screen,
/// y down)
fn cocoa_to_top_left(rect: NSRect, primary_height: f64) -> ScreenDimensions {
    ScreenDimensions {
        x: rect.origin.x.round() as i32,
        y: (primary_height - (rect.origin.y + rect.size.height)).round() as i32,
        width: rect.size.width.round() as i32,
        height: rect.size.height.round() as i32,
    }
}

/// The usable area (without the menu bar and the Dock) of each display.
///
/// NSScreen is only available on the main thread, which is where hotkeys, drag events
/// and synchronous commands are handled. Elsewhere this is empty, and the whole display
/// is used instead.
fn work_areas() -> HashMap<CGDirectDisplayID, ScreenDimensions> {
    let Some(mtm) = MainThreadMarker::new() else {
        return HashMap::new();
    };
    let screens = NSScreen::screens(mtm);
    if screens.count() == 0 {
        return HashMap::new();
    }
    // The first screen is the one with the menu bar, whose origin is the global origin
    let primary_height = screens.objectAtIndex(0).frame().size.height;
    screens
        .iter()
        .map(|screen| {
            (
                screen.CGDirectDisplayID(),
                cocoa_to_top_left(screen.visibleFrame(), primary_height),
            )
        })
        .collect()
}

impl Platform for MacOs {
    type Window = AXUIElement;

    fn frontmost_window() -> Result<AXUIElement, String> {
        let workspace = NSWorkspace::sharedWorkspace();
        let application = workspace
            .frontmostApplication()
            .ok_or("No frontmost application")?;
        let app = AXUIElement::application(application.processIdentifier());

        if let Ok(focused_window) = app.focused_window() {
            return Ok(focused_window);
        }

        // Fall back to the application's first window if none is focused
        let windows = app
            .windows()
            .map_err(|e| format!("Failed to get windows: {}", e))?;
        windows
            .iter()
            .next()
            .map(|window| window.clone())
            .ok_or_else(|| "No window found".to_string())
    }

    fn window_rect(window: &AXUIElement) -> Result<WindowRect, String> {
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
            .map_err(|e| e.to_string())
    }

    /// Elements obtained separately for the same window are equal (CFEqual), and equal
    /// elements have the same hash, so the owning process and the hash identify it.
    fn window_id(window: &AXUIElement) -> String {
        let mut pid = 0;
        unsafe {
            accessibility_sys::AXUIElementGetPid(window.as_concrete_TypeRef(), &mut pid);
        }
        let hash = unsafe { CFHash(window.as_CFTypeRef()) };
        format!("{}-{}", pid, hash)
    }

    fn monitors() -> Vec<Monitor> {
        const MAX_DISPLAYS: usize = 32;
        let mut displays: [CGDirectDisplayID; MAX_DISPLAYS] = [0; MAX_DISPLAYS];
        let mut count = 0u32;
        unsafe {
            CGGetActiveDisplayList(MAX_DISPLAYS as u32, displays.as_mut_ptr(), &mut count);
        }
        let work_areas = work_areas();

        // The main display (with the menu bar) is listed first
        displays[..(count as usize).min(MAX_DISPLAYS)]
            .iter()
            .map(|&display| {
                // In global coordinates with a top-left origin, like window rects
                let bounds = CGDisplayBounds(display);
                let bounds = ScreenDimensions {
                    x: bounds.origin.x.round() as i32,
                    y: bounds.origin.y.round() as i32,
                    width: bounds.size.width.round() as i32,
                    height: bounds.size.height.round() as i32,
                };
                Monitor {
                    id: format!("display-{}", display),
                    bounds,
                    work_area: work_areas.get(&display).copied().unwrap_or(bounds),
                }
            })
            .collect()
    }

    fn keep_above_overlay(window: &AXUIElement) -> bool {
        // Raising has nothing to undo: the window just stays in front
        let _ = window.raise();
        false
    }
}
