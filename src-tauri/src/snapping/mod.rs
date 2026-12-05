pub mod action;
pub mod common;
pub mod geometry;
pub mod window_rect;
pub mod window_state;

use crate::platform::{Native, Platform};
use action::LayoutAction;
use common::calculate_window_rect;

pub use geometry::ScreenDimensions;

#[cfg(test)]
mod layout_tests;

/// Snaps the frontmost window
pub fn snap_window(
    action: LayoutAction,
    app_handle: Option<&tauri::AppHandle>,
) -> Result<(), String> {
    let window = Native::frontmost_window()?;
    snap::<Native>(action, app_handle, &window)
}

/// Snaps a window according to the action, on the monitor that shows most of it
pub fn snap<P: Platform>(
    action: LayoutAction,
    app_handle: Option<&tauri::AppHandle>,
    window: &P::Window,
) -> Result<(), String> {
    P::prepare_to_snap(window);

    let current = P::window_rect(window)?;
    let monitor = P::monitor_for_window(window)?;
    let window_id = P::window_id(window);
    let connected: Vec<ScreenDimensions> = P::monitors().iter().map(|m| m.bounds).collect();

    let plan = calculate_window_rect(
        &window_id,
        action,
        monitor.work_area,
        Some(current),
        &connected,
        app_handle,
    );

    P::set_window_rect(window, plan.rect)?;

    // Remember where the window actually ended up (applications may adjust the size),
    // so a later snap can tell whether the user moved the window in between
    let applied = P::window_rect(window).unwrap_or(plan.rect);
    plan.commit(&window_id, applied);

    Ok(())
}
