//! Pure geometry for window snapping.
//!
//! Every target rectangle is first computed relative to the screen's origin,
//! then translated into absolute (desktop) coordinates and kept inside the
//! screen. Keeping the two coordinate spaces apart is what makes snapping work
//! on monitors whose origin is not (0, 0), including monitors with negative
//! coordinates (left of or above the primary monitor).

use serde::{Deserialize, Serialize};

use super::action::LayoutAction;
use super::window_rect::WindowRect;

/// Represents screen dimensions, in absolute desktop coordinates
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ScreenDimensions {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A zone in percentages (0-100) of the screen it is applied to
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ZonePercentRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Converts an absolute rect into coordinates relative to the screen's origin
pub fn to_screen_relative(rect: WindowRect, screen: ScreenDimensions) -> WindowRect {
    WindowRect {
        x: rect.x.saturating_sub(screen.x),
        y: rect.y.saturating_sub(screen.y),
        width: rect.width,
        height: rect.height,
    }
}

/// Converts a rect relative to the screen's origin into absolute coordinates.
///
/// Saturates instead of overflowing: zones are stored as floats, which can convert to
/// i32::MAX. `constrain_to_screen` then brings the rect back onto the screen.
pub fn to_absolute(rect: WindowRect, screen: ScreenDimensions) -> WindowRect {
    WindowRect {
        x: rect.x.saturating_add(screen.x),
        y: rect.y.saturating_add(screen.y),
        width: rect.width,
        height: rect.height,
    }
}

/// Keeps an absolute rect inside the screen: the size is capped to the screen's
/// size and the rect is moved so that it lies fully within the screen.
pub fn constrain_to_screen(rect: WindowRect, screen: ScreenDimensions) -> WindowRect {
    let width = rect.width.min(screen.width).max(1);
    let height = rect.height.min(screen.height).max(1);

    let max_x = (screen.x + screen.width - width).max(screen.x);
    let max_y = (screen.y + screen.height - height).max(screen.y);

    WindowRect {
        x: rect.x.min(max_x).max(screen.x),
        y: rect.y.min(max_y).max(screen.y),
        width,
        height,
    }
}

/// How much of a window (in each direction) must be on a screen for the user to be
/// able to reach it
const MIN_VISIBLE: i32 = 40;

/// Whether enough of a rect is on one of the screens for the user to reach it
pub fn is_reachable(rect: WindowRect, screens: &[ScreenDimensions]) -> bool {
    screens.iter().any(|screen| {
        let left = rect.x.max(screen.x) as i64;
        let right = (rect.x as i64 + rect.width as i64).min(screen.x as i64 + screen.width as i64);
        let top = rect.y.max(screen.y) as i64;
        let bottom =
            (rect.y as i64 + rect.height as i64).min(screen.y as i64 + screen.height as i64);
        let min_width = MIN_VISIBLE.min(rect.width) as i64;
        let min_height = MIN_VISIBLE.min(rect.height) as i64;
        right - left >= min_width && bottom - top >= min_height
    })
}

/// Calculates the target rect for an action, relative to the screen's origin.
///
/// `current` must also be relative to the screen's origin. `zone` is the zone to
/// apply for `LayoutAction::ApplyZone`. Returns `None` when the action does not
/// produce a screen-relative target (for example when no zone was found, or for
/// actions handled elsewhere such as `Restore`).
pub fn relative_target_rect(
    action: &LayoutAction,
    screen: ScreenDimensions,
    current: WindowRect,
    zone: Option<ZonePercentRect>,
) -> Option<WindowRect> {
    let rect = match action {
        LayoutAction::LeftHalf => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 2,
            height: screen.height,
        },
        LayoutAction::RightHalf => WindowRect {
            x: screen.width / 2,
            y: 0,
            width: screen.width / 2,
            height: screen.height,
        },
        LayoutAction::CenterHalf => WindowRect {
            x: screen.width / 4,
            y: 0,
            width: screen.width / 2,
            height: screen.height,
        },
        LayoutAction::TopHalf => WindowRect {
            x: 0,
            y: 0,
            width: screen.width,
            height: screen.height / 2,
        },
        LayoutAction::BottomHalf => WindowRect {
            x: 0,
            y: screen.height / 2,
            width: screen.width,
            height: screen.height / 2,
        },
        LayoutAction::TopLeft => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 2,
            height: screen.height / 2,
        },
        LayoutAction::TopRight => WindowRect {
            x: screen.width / 2,
            y: 0,
            width: screen.width / 2,
            height: screen.height / 2,
        },
        LayoutAction::BottomLeft => WindowRect {
            x: 0,
            y: screen.height / 2,
            width: screen.width / 2,
            height: screen.height / 2,
        },
        LayoutAction::BottomRight => WindowRect {
            x: screen.width / 2,
            y: screen.height / 2,
            width: screen.width / 2,
            height: screen.height / 2,
        },
        LayoutAction::FirstThird => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::CenterThird => WindowRect {
            x: screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::LastThird => WindowRect {
            x: 2 * screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::FirstTwoThirds => WindowRect {
            x: 0,
            y: 0,
            width: 2 * screen.width / 3,
            height: screen.height,
        },
        LayoutAction::LastTwoThirds => WindowRect {
            x: screen.width / 3,
            y: 0,
            width: 2 * screen.width / 3,
            height: screen.height,
        },
        LayoutAction::Maximize => WindowRect {
            x: 0,
            y: 0,
            width: screen.width,
            height: screen.height,
        },
        LayoutAction::AlmostMaximize => WindowRect {
            x: (screen.width as f32 * 0.01) as i32,
            y: (screen.height as f32 * 0.01) as i32,
            width: (screen.width as f32 * 0.98) as i32,
            height: (screen.height as f32 * 0.98) as i32,
        },
        LayoutAction::MaximizeHeight => WindowRect {
            x: current.x,
            y: 0,
            width: current.width,
            height: screen.height,
        },
        LayoutAction::Smaller => WindowRect {
            x: current.x + current.width / 10,
            y: current.y + current.height / 10,
            width: current.width * 8 / 10,
            height: current.height * 8 / 10,
        },
        LayoutAction::Larger => WindowRect {
            x: current.x - current.width / 10,
            y: current.y - current.height / 10,
            width: current.width * 12 / 10,
            height: current.height * 12 / 10,
        },
        LayoutAction::Center => WindowRect {
            x: (screen.width - current.width) / 2,
            y: (screen.height - current.height) / 2,
            width: current.width,
            height: current.height,
        },
        LayoutAction::CenterProminently => WindowRect {
            x: (screen.width - 9 * current.width / 10) / 2,
            y: (screen.height - 9 * current.height / 10) / 2,
            width: 9 * current.width / 10,
            height: 9 * current.height / 10,
        },
        LayoutAction::MoveLeft => WindowRect {
            x: current.x - current.width,
            y: current.y,
            width: current.width,
            height: current.height,
        },
        LayoutAction::MoveRight => WindowRect {
            x: current.x + current.width,
            y: current.y,
            width: current.width,
            height: current.height,
        },
        LayoutAction::MoveUp => WindowRect {
            x: current.x,
            y: current.y - current.height,
            width: current.width,
            height: current.height,
        },
        LayoutAction::MoveDown => WindowRect {
            x: current.x,
            y: current.y + current.height,
            width: current.width,
            height: current.height,
        },
        LayoutAction::FirstFourth => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 4,
            height: screen.height,
        },
        LayoutAction::SecondFourth => WindowRect {
            x: screen.width / 4,
            y: 0,
            width: screen.width / 4,
            height: screen.height,
        },
        LayoutAction::ThirdFourth => WindowRect {
            x: 2 * screen.width / 4,
            y: 0,
            width: screen.width / 4,
            height: screen.height,
        },
        LayoutAction::LastFourth => WindowRect {
            x: 3 * screen.width / 4,
            y: 0,
            width: screen.width / 4,
            height: screen.height,
        },
        LayoutAction::FirstThreeFourths => WindowRect {
            x: 0,
            y: 0,
            width: 3 * screen.width / 4,
            height: screen.height,
        },
        LayoutAction::LastThreeFourths => WindowRect {
            x: screen.width / 4,
            y: 0,
            width: 3 * screen.width / 4,
            height: screen.height,
        },
        LayoutAction::TopLeftSixth => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::TopCenterSixth => WindowRect {
            x: screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::TopRightSixth => WindowRect {
            x: 2 * screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::BottomLeftSixth => WindowRect {
            x: 0,
            y: screen.height / 2,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::BottomCenterSixth => WindowRect {
            x: screen.width / 3,
            y: screen.height / 2,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::BottomRightSixth => WindowRect {
            x: 2 * screen.width / 3,
            y: screen.height / 2,
            width: screen.width / 3,
            height: screen.height / 2,
        },
        LayoutAction::TopLeftThird => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::TopRightThird => WindowRect {
            x: 2 * screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::BottomLeftThird => WindowRect {
            x: 0,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        LayoutAction::BottomRightThird => WindowRect {
            x: 2 * screen.width / 3,
            y: 0,
            width: screen.width / 3,
            height: screen.height,
        },
        // Zone coordinates are percentages (0-100) of the screen
        LayoutAction::ApplyZone { .. } => {
            let zone = zone?;
            WindowRect {
                x: ((zone.x / 100.0) * screen.width as f64) as i32,
                y: ((zone.y / 100.0) * screen.height as f64) as i32,
                width: ((zone.width / 100.0) * screen.width as f64) as i32,
                height: ((zone.height / 100.0) * screen.height as f64) as i32,
            }
        }
        LayoutAction::Restore
        | LayoutAction::NextDisplay
        | LayoutAction::PreviousDisplay
        | LayoutAction::ActivateLayout { .. } => return None,
    };

    Some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRIMARY: ScreenDimensions = ScreenDimensions {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    // A monitor to the left of the primary one: negative coordinates
    const LEFT: ScreenDimensions = ScreenDimensions {
        x: -1920,
        y: 0,
        width: 1920,
        height: 1080,
    };
    // A monitor to the right of the primary one
    const RIGHT: ScreenDimensions = ScreenDimensions {
        x: 1920,
        y: 0,
        width: 1920,
        height: 1080,
    };
    // A work area that starts below a 40px taskbar at the top
    const TOP_TASKBAR: ScreenDimensions = ScreenDimensions {
        x: 0,
        y: 40,
        width: 1920,
        height: 1040,
    };

    fn rect(x: i32, y: i32, width: i32, height: i32) -> WindowRect {
        WindowRect {
            x,
            y,
            width,
            height,
        }
    }

    /// Mirrors how calculate_window_rect combines the helpers
    fn snap(
        action: LayoutAction,
        screen: ScreenDimensions,
        current_absolute: WindowRect,
        zone: Option<ZonePercentRect>,
    ) -> Option<WindowRect> {
        let current = to_screen_relative(current_absolute, screen);
        relative_target_rect(&action, screen, current, zone)
            .map(|r| constrain_to_screen(to_absolute(r, screen), screen))
    }

    #[test]
    fn left_half_on_monitor_with_negative_coordinates_stays_on_that_monitor() {
        let result = snap(
            LayoutAction::LeftHalf,
            LEFT,
            rect(-1500, 100, 800, 600),
            None,
        );
        assert_eq!(result, Some(rect(-1920, 0, 960, 1080)));
    }

    #[test]
    fn right_half_on_secondary_monitor() {
        let result = snap(
            LayoutAction::RightHalf,
            RIGHT,
            rect(2000, 100, 800, 600),
            None,
        );
        assert_eq!(result, Some(rect(2880, 0, 960, 1080)));
    }

    #[test]
    fn zone_is_applied_relative_to_the_window_screen() {
        let zone = ZonePercentRect {
            x: 50.0,
            y: 0.0,
            width: 50.0,
            height: 100.0,
        };
        let result = snap(
            LayoutAction::ApplyZone { zone_number: 1 },
            RIGHT,
            rect(2000, 100, 800, 600),
            Some(zone),
        );
        assert_eq!(result, Some(rect(2880, 0, 960, 1080)));

        let result = snap(
            LayoutAction::ApplyZone { zone_number: 1 },
            TOP_TASKBAR,
            rect(10, 100, 800, 600),
            Some(zone),
        );
        assert_eq!(result, Some(rect(960, 40, 960, 1040)));
    }

    #[test]
    fn missing_zone_produces_no_target() {
        let result = snap(
            LayoutAction::ApplyZone { zone_number: 3 },
            PRIMARY,
            rect(10, 10, 100, 100),
            None,
        );
        assert_eq!(result, None);
    }

    #[test]
    fn actions_based_on_the_current_rect_do_not_add_the_screen_offset_twice() {
        let current = rect(2000, 100, 800, 600);

        let result = snap(LayoutAction::MaximizeHeight, RIGHT, current, None);
        assert_eq!(result, Some(rect(2000, 0, 800, 1080)));

        let result = snap(LayoutAction::Smaller, RIGHT, current, None);
        assert_eq!(result, Some(rect(2080, 160, 640, 480)));

        let result = snap(LayoutAction::MoveDown, RIGHT, current, None);
        assert_eq!(result, Some(rect(2000, 480, 800, 600)));

        let result = snap(
            LayoutAction::MoveRight,
            LEFT,
            rect(-1800, 100, 800, 600),
            None,
        );
        assert_eq!(result, Some(rect(-1000, 100, 800, 600)));
    }

    #[test]
    fn center_on_secondary_monitor() {
        let result = snap(LayoutAction::Center, RIGHT, rect(1950, 10, 800, 600), None);
        assert_eq!(result, Some(rect(2480, 240, 800, 600)));
    }

    #[test]
    fn work_area_offset_is_respected() {
        let result = snap(
            LayoutAction::TopHalf,
            TOP_TASKBAR,
            rect(10, 100, 800, 600),
            None,
        );
        assert_eq!(result, Some(rect(0, 40, 1920, 520)));
    }

    #[test]
    fn constrain_keeps_the_window_fully_inside_the_screen() {
        // Moving past the right edge stops at the edge
        assert_eq!(
            constrain_to_screen(rect(3500, 0, 800, 600), RIGHT),
            rect(3040, 0, 800, 600)
        );
        // Moving past the left edge of a monitor with negative coordinates
        assert_eq!(
            constrain_to_screen(rect(-2500, -50, 800, 600), LEFT),
            rect(-1920, 0, 800, 600)
        );
        // Growing beyond the screen is capped to the screen size
        assert_eq!(
            constrain_to_screen(rect(-10, -10, 2500, 1500), PRIMARY),
            rect(0, 0, 1920, 1080)
        );
    }

    #[test]
    fn actions_handled_by_the_caller_produce_no_target() {
        for action in [
            LayoutAction::Restore,
            LayoutAction::NextDisplay,
            LayoutAction::PreviousDisplay,
            LayoutAction::ActivateLayout {
                layout_id: "layout".to_string(),
            },
        ] {
            assert_eq!(snap(action, PRIMARY, rect(10, 10, 100, 100), None), None);
        }
    }

    #[test]
    fn out_of_range_zones_stay_on_screen() {
        let zone = ZonePercentRect {
            x: 1e20,
            y: -1e20,
            width: 50.0,
            height: 1e20,
        };
        let relative = relative_target_rect(
            &LayoutAction::ApplyZone { zone_number: 1 },
            RIGHT,
            rect(0, 0, 800, 600),
            Some(zone),
        )
        .unwrap();
        let target = constrain_to_screen(to_absolute(relative, RIGHT), RIGHT);
        assert_eq!(target, rect(1920 + 960, 0, 960, 1080));
    }

    #[test]
    fn reachable_rects() {
        let screens = [PRIMARY, RIGHT];
        assert!(is_reachable(rect(100, 100, 800, 600), &screens));
        // Across two screens
        assert!(is_reachable(rect(1500, 100, 800, 600), &screens));
        // Mostly off screen, but with enough left to grab
        assert!(is_reachable(rect(-760, 100, 800, 600), &screens));
        // On a screen that is no longer connected
        assert!(!is_reachable(rect(-1500, 100, 800, 600), &screens));
        assert!(!is_reachable(rect(-790, 100, 800, 600), &screens));
        assert!(!is_reachable(rect(100, 2000, 800, 600), &screens));
    }
}
