use ::accessibility::AXUIElement;
use accessibility::{AXUIElementActions, AXUIElementAttributes};
use core_graphics_types::geometry::{CGPoint, CGRect, CGSize};
use display_info::DisplayInfo;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSScreen, NSWorkspace};
use objc2_foundation::NSRect;
use std::cmp;

use crate::snapping::common::ScreenDimensions;

/// Get the frontmost window on macOS
pub fn get_frontmost_window() -> Result<AXUIElement, String> {
    let workspace = NSWorkspace::sharedWorkspace();
    let frontmost_application = workspace.frontmostApplication().ok_or("No frontmost application")?;

    let frontmost_application_pid = frontmost_application.processIdentifier();

    let app = AXUIElement::application(frontmost_application_pid);

    if let Ok(focused_window) = app.focused_window() {
        return Ok(focused_window);
    }

    // Fallback to first window if no focused window
    let windows = app.windows().map_err(|e| format!("Failed to get windows: {}", e))?;
    if let Some(window) = windows.iter().next() {
        return Ok(window.clone());
    }

    Err("No window found".to_string())
}

/// Raise/bring window to front on macOS
/// This ensures the dragged window stays above the overlay
pub fn raise_window(window: &AXUIElement) -> Result<(), String> {    
    // Try to perform the AXRaise action to bring window to front
    // This should work for most windows
    if window.raise().map_err(|e| e.to_string()).is_ok() {
        return Ok(());
    }

    Err("Failed to raise window".to_string())
}

/// Get screen dimensions for a window on macOS: the usable area (excluding the menu bar
/// and the Dock) of the screen that contains most of the window, in the top-left based
/// coordinates used by the accessibility API.
pub fn get_screen_dimensions_for_window(window: &AXUIElement) -> Result<ScreenDimensions, String> {
    let frame = match window.frame() {
        Ok(frame) => Some(frame),
        // Without the window's frame there's no telling which screen it is on, unless
        // there is only one
        Err(e) if DisplayInfo::all().map_or(true, |screens| screens.len() > 1) => {
            return Err(format!("Failed to get window frame: {}", e));
        }
        Err(_) => None,
    };

    // NSScreen is only available on the main thread, which is where hotkeys and drag
    // events are handled. Fall back to the full display bounds elsewhere.
    if let Some(mtm) = MainThreadMarker::new() {
        if let Some(screen) = visible_screen_area(frame, mtm) {
            return Ok(screen);
        }
    }

    let screens = DisplayInfo::all().map_err(|e| e.to_string())?;
    let screen = match frame {
        Some(frame) => screen_with_rect(frame, screens)?,
        None => screens.first().ok_or("No screens found")?.clone(),
    };

    Ok(ScreenDimensions {
        x: screen.x,
        y: screen.y,
        width: screen.width as i32,
        height: screen.height as i32,
    })
}

/// Converts a Cocoa screen rect (origin at the bottom-left of the primary screen, y up)
/// to the accessibility API's coordinates (origin at the top-left of the primary
/// screen, y down)
fn cocoa_to_top_left(rect: NSRect, primary_height: f64) -> CGRect {
    CGRect::new(
        &CGPoint::new(rect.origin.x, primary_height - (rect.origin.y + rect.size.height)),
        &CGSize::new(rect.size.width, rect.size.height),
    )
}

fn visible_screen_area(window_frame: Option<CGRect>, mtm: MainThreadMarker) -> Option<ScreenDimensions> {
    let screens = NSScreen::screens(mtm);
    if screens.count() == 0 {
        return None;
    }

    // The first screen is the one with the menu bar, whose origin is the global origin
    let primary_height = screens.objectAtIndex(0).frame().size.height;

    let mut best: Option<(f64, NSRect)> = None;
    for index in 0..screens.count() {
        let screen = screens.objectAtIndex(index);
        let screen_frame = cocoa_to_top_left(screen.frame(), primary_height);
        let contained = window_frame
            .map(|frame| rect_contained_percentage(frame, screen_frame))
            .unwrap_or(0.0);
        if best.map_or(true, |(best_contained, _)| contained > best_contained) {
            best = Some((contained, screen.visibleFrame()));
        }
    }

    let (_, visible) = best?;
    let visible = cocoa_to_top_left(visible, primary_height);
    Some(ScreenDimensions {
        x: visible.origin.x.round() as i32,
        y: visible.origin.y.round() as i32,
        width: visible.size.width.round() as i32,
        height: visible.size.height.round() as i32,
    })
}

// Helper functions for screen calculations

fn rect_intersection(rect1: CGRect, rect2: CGRect) -> CGRect {
    let intersection_bottom_left_point = cmp::max_by(rect1.origin.x, rect2.origin.x, |a, b| {
        a.partial_cmp(b).unwrap()
    });
    let intersection_bottom_right_point = cmp::min_by(
        rect1.origin.x + rect1.size.width,
        rect2.origin.x + rect2.size.width,
        |a, b| a.partial_cmp(b).unwrap(),
    );
    let intersection_top_left_point = cmp::max_by(rect1.origin.y, rect2.origin.y, |a, b| {
        a.partial_cmp(b).unwrap()
    });
    let intersection_top_right_point = cmp::min_by(
        rect1.origin.y + rect1.size.height,
        rect2.origin.y + rect2.size.height,
        |a, b| a.partial_cmp(b).unwrap(),
    );
    // Rects that don't overlap have no intersection. Without clamping, two negative
    // sides would multiply into a positive area.
    let intersection_width = (intersection_bottom_right_point - intersection_bottom_left_point).max(0.0);
    let intersection_height = (intersection_top_right_point - intersection_top_left_point).max(0.0);
    CGRect::new(
        &CGPoint::new(intersection_bottom_left_point, intersection_top_left_point),
        &CGSize::new(intersection_width, intersection_height),
    )
}

fn rect_contained_percentage(rect: CGRect, screen_rect: CGRect) -> f64 {
    let area = rect.size.width * rect.size.height;
    if area <= 0.0 {
        return 0.0;
    }
    let intersection_area = rect_intersection(rect, screen_rect);
    (intersection_area.size.width * intersection_area.size.height) / area
}

fn display_rect(screen: &DisplayInfo) -> CGRect {
    CGRect::new(
        &CGPoint::new(screen.x as f64, screen.y as f64),
        &CGSize::new(screen.width as f64, screen.height as f64),
    )
}

fn screen_with_rect(rect: CGRect, screens: Vec<DisplayInfo>) -> Result<DisplayInfo, String> {
    let mut return_screen = screens.first().ok_or("No screens found")?.clone();
    let mut rect_contained_highest_percentage = 0.0;
    for screen in screens {
        let rect_contained_percentage = rect_contained_percentage(rect, display_rect(&screen));
        if rect_contained_percentage > rect_contained_highest_percentage {
            rect_contained_highest_percentage = rect_contained_percentage;
            return_screen = screen.clone();
        }
    }
    Ok(return_screen)
}

