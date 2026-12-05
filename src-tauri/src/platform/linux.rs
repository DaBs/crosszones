use super::{Monitor, Platform};
use crate::snapping::geometry::ScreenDimensions;
use crate::snapping::window_rect::WindowRect;

/// Linux support is not implemented yet: monitors are listed (for the zone editor), but
/// windows can't be found or moved.
pub struct Linux;

const UNSUPPORTED: &str = "Moving windows is not supported on Linux yet";

impl Platform for Linux {
    type Window = ();

    fn frontmost_window() -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    fn window_rect(_window: &()) -> Result<WindowRect, String> {
        Err(UNSUPPORTED.to_string())
    }

    fn set_window_rect(_window: &(), _rect: WindowRect) -> Result<(), String> {
        Err(UNSUPPORTED.to_string())
    }

    fn window_id(_window: &()) -> String {
        String::new()
    }

    fn monitors() -> Vec<Monitor> {
        let mut displays = display_info::DisplayInfo::all().unwrap_or_default();
        displays.sort_by_key(|display| !display.is_primary);
        displays
            .into_iter()
            .map(|display| {
                let bounds = ScreenDimensions {
                    x: display.x,
                    y: display.y,
                    width: display.width as i32,
                    height: display.height as i32,
                };
                Monitor {
                    id: format!("display-{}", display.id),
                    bounds,
                    work_area: bounds,
                }
            })
            .collect()
    }

    fn keep_above_overlay(_window: &()) -> bool {
        false
    }
}
