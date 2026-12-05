use crate::snapping::action::LayoutAction;
use crate::snapping::geometry::{
    constrain_to_screen, relative_target_rect, to_absolute, to_screen_relative, ZonePercentRect,
};
use crate::snapping::window_rect::WindowRect;
use crate::snapping::window_state::{
    get_snap_history, history_after_snap, remove_snap_history, set_snap_history,
};
use crate::store::zone_layouts;

pub use crate::snapping::geometry::ScreenDimensions;

/// Looks up a zone of the active zone layout by its number
fn find_active_zone(app_handle: Option<&tauri::AppHandle>, zone_number: u32) -> Option<ZonePercentRect> {
    let app = app_handle?;
    let active_layout_id = zone_layouts::get_active_zone_layout_id(app.clone()).ok()??;
    let layout = zone_layouts::get_zone_layout(app.clone(), active_layout_id).ok()??;
    let zone = layout.zones.iter().find(|z| z.number == zone_number)?;

    Some(ZonePercentRect {
        x: zone.x,
        y: zone.y,
        width: zone.width,
        height: zone.height,
    })
}

/// Calculate the window position and size based on the layout action and screen dimensions.
///
/// `screen` and `current_rect` are in absolute desktop coordinates, and so is the result.
pub fn calculate_window_rect(
    window_id: &str,
    action: LayoutAction,
    screen: ScreenDimensions,
    current_rect: Option<WindowRect>,
    app_handle: Option<&tauri::AppHandle>,
) -> WindowRect {
    // Default to full screen if no current rect is provided
    let current = current_rect.unwrap_or(WindowRect {
        x: screen.x,
        y: screen.y,
        width: screen.width,
        height: screen.height,
    });

    // Restore returns the window to where it was before we started snapping it. The
    // stored rect is already absolute, and may be on another screen.
    if action == LayoutAction::Restore {
        return remove_snap_history(window_id)
            .map(|history| history.restore_rect)
            .unwrap_or(current);
    }

    let zone = match action {
        LayoutAction::ApplyZone(zone_number) => find_active_zone(app_handle, zone_number),
        _ => None,
    };

    let target = relative_target_rect(&action, screen, to_screen_relative(current, screen), zone)
        .map(|relative| constrain_to_screen(to_absolute(relative, screen), screen));

    // Actions without a target (unknown zone, display actions not implemented yet)
    // leave the window where it is
    let Some(target) = target else {
        return current;
    };

    let history = history_after_snap(get_snap_history(window_id), current, target);
    set_snap_history(window_id, history);

    target
}
