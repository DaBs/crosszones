use crate::snapping::action::LayoutAction;
use crate::snapping::geometry::{
    constrain_to_screen, is_reachable, relative_target_rect, to_absolute, to_screen_relative,
    ZonePercentRect,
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

/// The screens that are connected now, in the same coordinates as window rects
fn connected_screens() -> Vec<ScreenDimensions> {
    display_info::DisplayInfo::all()
        .map(|displays| {
            displays
                .into_iter()
                .map(|display| ScreenDimensions {
                    x: display.x,
                    y: display.y,
                    width: display.width as i32,
                    height: display.height as i32,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// How a snap changes the window's snap history once it has been applied
#[derive(Debug, Clone, Copy, PartialEq)]
enum HistoryChange {
    /// The window wasn't moved
    None,
    /// The window was snapped from this rect
    Snapped { from: WindowRect },
    /// The window was restored to where it was before it was snapped
    Restored,
}

/// Where to put a window, and how to update its snap history once it is there
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapPlan {
    pub rect: WindowRect,
    history: HistoryChange,
}

impl SnapPlan {
    /// Updates the window's snap history after the window was moved to `applied`, which
    /// may differ slightly from `rect` (applications can adjust the size they are given).
    /// Call this only once the window was moved, so a failed snap or restore can be retried.
    pub fn commit(&self, window_id: &str, applied: WindowRect) {
        match self.history {
            HistoryChange::None => {}
            HistoryChange::Snapped { from } => {
                let history = history_after_snap(get_snap_history(window_id), from, applied);
                set_snap_history(window_id, history);
            }
            HistoryChange::Restored => {
                remove_snap_history(window_id);
            }
        }
    }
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
) -> SnapPlan {
    // Default to full screen if no current rect is provided
    let current = current_rect.unwrap_or(WindowRect {
        x: screen.x,
        y: screen.y,
        width: screen.width,
        height: screen.height,
    });

    let unchanged = SnapPlan {
        rect: current,
        history: HistoryChange::None,
    };

    // Restore returns the window to where it was before we started snapping it. The
    // stored rect is already absolute, and may be on another screen.
    if action == LayoutAction::Restore {
        let Some(history) = get_snap_history(window_id) else {
            return unchanged;
        };
        // The screen the window was on may have been disconnected since
        let screens = connected_screens();
        let rect = if screens.is_empty() || is_reachable(history.restore_rect, &screens) {
            history.restore_rect
        } else {
            constrain_to_screen(history.restore_rect, screen)
        };
        return SnapPlan {
            rect,
            history: HistoryChange::Restored,
        };
    }

    let zone = match action {
        LayoutAction::ApplyZone { zone_number } => find_active_zone(app_handle, zone_number),
        _ => None,
    };

    let target = relative_target_rect(&action, screen, to_screen_relative(current, screen), zone)
        .map(|relative| constrain_to_screen(to_absolute(relative, screen), screen));

    // Actions without a target (unknown zone, display actions not implemented yet)
    // leave the window where it is
    match target {
        Some(target) => SnapPlan {
            rect: target,
            history: HistoryChange::Snapped { from: current },
        },
        None => unchanged,
    }
}
