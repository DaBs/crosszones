//! Platform-independent tests for the snapping geometry.
//!
//! Everything here runs identically on Windows, macOS and Linux: the platform layers only
//! translate OS window/monitor coordinates into `ScreenDimensions`/`WindowRect` and back, so
//! if the maths is wrong here it is wrong everywhere.
//!
//! Tests marked `#[ignore = "BUG: ..."]` document known bugs. Run them with
//! `cargo test -- --ignored`; remove the attribute once the bug is fixed.

use super::*;
use crate::snapping::action::{ActionPayload, LayoutAction as A};
use std::sync::atomic::{AtomicUsize, Ordering};

// The restore state store is global, so every test gets its own window id.
fn unique_id() -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    format!("test-window-{}", N.fetch_add(1, Ordering::Relaxed))
}

fn rect(x: i32, y: i32, width: i32, height: i32) -> WindowRect {
    WindowRect { x, y, width, height }
}

fn screen(x: i32, y: i32, width: i32, height: i32) -> ScreenDimensions {
    ScreenDimensions { x, y, width, height }
}

fn no_zones(_: u32) -> Option<Zone> {
    None
}

fn snap(action: LayoutAction, s: ScreenDimensions, current: WindowRect) -> WindowRect {
    calculate_window_rect_with_zones(&unique_id(), action, s, Some(current), &no_zones)
}

/// Expected rects for a 1920x1080 work area at the origin.
fn fixed_layouts() -> Vec<(LayoutAction, WindowRect)> {
    vec![
        (A::LeftHalf, rect(0, 0, 960, 1080)),
        (A::RightHalf, rect(960, 0, 960, 1080)),
        (A::CenterHalf, rect(480, 0, 960, 1080)),
        (A::TopHalf, rect(0, 0, 1920, 540)),
        (A::BottomHalf, rect(0, 540, 1920, 540)),
        (A::TopLeft, rect(0, 0, 960, 540)),
        (A::TopRight, rect(960, 0, 960, 540)),
        (A::BottomLeft, rect(0, 540, 960, 540)),
        (A::BottomRight, rect(960, 540, 960, 540)),
        (A::FirstThird, rect(0, 0, 640, 1080)),
        (A::CenterThird, rect(640, 0, 640, 1080)),
        (A::LastThird, rect(1280, 0, 640, 1080)),
        (A::FirstTwoThirds, rect(0, 0, 1280, 1080)),
        (A::LastTwoThirds, rect(640, 0, 1280, 1080)),
        (A::FirstFourth, rect(0, 0, 480, 1080)),
        (A::SecondFourth, rect(480, 0, 480, 1080)),
        (A::ThirdFourth, rect(960, 0, 480, 1080)),
        (A::LastFourth, rect(1440, 0, 480, 1080)),
        (A::FirstThreeFourths, rect(0, 0, 1440, 1080)),
        (A::LastThreeFourths, rect(480, 0, 1440, 1080)),
        (A::TopLeftSixth, rect(0, 0, 640, 540)),
        (A::TopCenterSixth, rect(640, 0, 640, 540)),
        (A::TopRightSixth, rect(1280, 0, 640, 540)),
        (A::BottomLeftSixth, rect(0, 540, 640, 540)),
        (A::BottomCenterSixth, rect(640, 540, 640, 540)),
        (A::BottomRightSixth, rect(1280, 540, 640, 540)),
        (A::Maximize, rect(0, 0, 1920, 1080)),
        (A::AlmostMaximize, rect(19, 10, 1881, 1058)),
    ]
}

#[test]
fn fixed_layouts_on_primary_screen() {
    let s = screen(0, 0, 1920, 1080);
    let current = rect(100, 100, 800, 600);
    for (action, expected) in fixed_layouts() {
        assert_eq!(snap(action.clone(), s, current), expected, "{:?}", action);
    }
}

/// A second monitor to the right of the primary one, and a work area pushed down by a
/// top taskbar/menu bar. Every layout must land on *that* screen.
#[test]
fn fixed_layouts_are_offset_by_screen_origin() {
    for s in [screen(1920, 0, 1920, 1080), screen(0, 40, 1920, 1080)] {
        let current = rect(s.x + 100, s.y + 100, 800, 600);
        for (action, expected) in fixed_layouts() {
            let expected = rect(expected.x + s.x, expected.y + s.y, expected.width, expected.height);
            assert_eq!(snap(action.clone(), s, current), expected, "{:?} on {:?}", action, s);
        }
    }
}

#[test]
fn odd_sized_screen_halves_do_not_overlap() {
    let s = screen(0, 0, 1921, 1081);
    let left = snap(A::LeftHalf, s, rect(0, 0, 100, 100));
    let right = snap(A::RightHalf, s, rect(0, 0, 100, 100));
    assert!(left.x + left.width <= right.x, "{:?} overlaps {:?}", left, right);
}

#[test]
fn relative_actions_use_current_rect() {
    let s = screen(0, 0, 1920, 1080);
    let current = rect(200, 100, 1000, 500);
    assert_eq!(snap(A::Center, s, current), rect(460, 290, 1000, 500));
    assert_eq!(snap(A::MaximizeHeight, s, current), rect(200, 0, 1000, 1080));
    assert_eq!(snap(A::Smaller, s, current), rect(300, 150, 800, 400));
    assert_eq!(snap(A::Larger, s, current), rect(100, 50, 1200, 600));
    assert_eq!(snap(A::MoveRight, s, current), rect(1200, 100, 1000, 500));
    assert_eq!(snap(A::MoveDown, s, current), rect(200, 600, 1000, 500));
}

#[test]
fn unimplemented_display_moves_leave_window_alone() {
    let s = screen(0, 0, 1920, 1080);
    let current = rect(200, 100, 1000, 500);
    assert_eq!(snap(A::NextDisplay, s, current), current);
    assert_eq!(snap(A::PreviousDisplay, s, current), current);
}

#[test]
fn restore_returns_rect_from_before_last_snap() {
    let s = screen(0, 0, 1920, 1080);
    let id = unique_id();
    let original = rect(300, 200, 800, 600);

    let snapped = calculate_window_rect_with_zones(&id, A::LeftHalf, s, Some(original), &no_zones);
    assert_eq!(snapped, rect(0, 0, 960, 1080));

    let restored = calculate_window_rect_with_zones(&id, A::Restore, s, Some(snapped), &no_zones);
    assert_eq!(restored, original);
}

#[test]
fn restore_state_is_per_window() {
    let s = screen(0, 0, 1920, 1080);
    let (a, b) = (unique_id(), unique_id());
    calculate_window_rect_with_zones(&a, A::LeftHalf, s, Some(rect(10, 10, 300, 300)), &no_zones);
    calculate_window_rect_with_zones(&b, A::LeftHalf, s, Some(rect(50, 50, 500, 500)), &no_zones);
    let restored_a =
        calculate_window_rect_with_zones(&a, A::Restore, s, Some(rect(0, 0, 960, 1080)), &no_zones);
    assert_eq!(restored_a, rect(10, 10, 300, 300));
}

// ---------------------------------------------------------------------------------------------
// Zones
// ---------------------------------------------------------------------------------------------

fn zone(number: u32, x: f64, y: f64, width: f64, height: f64) -> Zone {
    Zone { id: format!("z{number}"), x, y, width, height, number }
}

fn two_column_layout() -> ZoneLayout {
    ZoneLayout {
        id: "layout".into(),
        name: "Two columns".into(),
        zones: vec![zone(1, 0.0, 0.0, 50.0, 100.0), zone(2, 50.0, 0.0, 50.0, 100.0)],
        screen_width: None,
        screen_height: None,
    }
}

use crate::store::zone_layouts::ZoneLayout;

#[test]
fn zone_to_rect_converts_percentages() {
    let s = screen(0, 0, 2000, 1000);
    assert_eq!(zone_to_rect(&zone(1, 25.0, 10.0, 50.0, 80.0), s), rect(500, 100, 1000, 800));
}

#[test]
fn apply_zone_on_primary_screen() {
    let s = screen(0, 0, 1920, 1080);
    let lookup = |n: u32| two_column_layout().zones.into_iter().find(|z| z.number == n);
    let r = calculate_window_rect_with_zones(&unique_id(), A::ApplyZone(2), s, Some(rect(0, 0, 10, 10)), &lookup);
    assert_eq!(r, rect(960, 0, 960, 1080));
}

#[test]
fn apply_unknown_zone_leaves_window_alone() {
    let s = screen(0, 0, 1920, 1080);
    let current = rect(123, 45, 600, 400);
    let lookup = |n: u32| two_column_layout().zones.into_iter().find(|z| z.number == n);
    let r = calculate_window_rect_with_zones(&unique_id(), A::ApplyZone(9), s, Some(current), &lookup);
    assert_eq!(r, current);
}

#[test]
#[ignore = "BUG: ApplyZone returns before the screen origin is added, so zones on a non-primary monitor (or below a top menu bar) are applied to the primary monitor"]
fn apply_zone_on_secondary_screen() {
    let s = screen(1920, 0, 1920, 1080);
    let lookup = |n: u32| two_column_layout().zones.into_iter().find(|z| z.number == n);
    let r = calculate_window_rect_with_zones(&unique_id(), A::ApplyZone(1), s, Some(rect(2000, 10, 10, 10)), &lookup);
    assert_eq!(r, rect(1920, 0, 960, 1080));
}

#[test]
fn zone_hit_testing() {
    let layout = two_column_layout();
    let s = screen(0, 0, 1920, 1080);
    assert_eq!(layout.get_zone_at_position(100, 500, s).map(|z| z.number), Some(1));
    assert_eq!(layout.get_zone_at_position(1500, 500, s).map(|z| z.number), Some(2));
    assert_eq!(layout.get_zone_at_position(3000, 500, s).map(|z| z.number), None);

    // Same layout on a monitor to the right: coordinates are global.
    let s2 = screen(1920, 0, 1920, 1080);
    assert_eq!(layout.get_zone_at_position(2000, 500, s2).map(|z| z.number), Some(1));
    assert_eq!(layout.get_zone_at_position(3500, 500, s2).map(|z| z.number), Some(2));
}

// ---------------------------------------------------------------------------------------------
// Screen constraints / multi-monitor arrangements
// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "BUG: constrain_to_screen clamps x/y to >= 0, so monitors left of or above the primary (negative origin) snap windows onto the primary monitor"]
fn layouts_on_monitor_left_of_primary() {
    let s = screen(-1920, 0, 1920, 1080);
    assert_eq!(snap(A::LeftHalf, s, rect(-1500, 100, 800, 600)), rect(-1920, 0, 960, 1080));
}

#[test]
#[ignore = "BUG: constrain_to_screen allows x up to screen.x + screen.width, so a window can be moved entirely off-screen"]
fn move_never_pushes_window_fully_off_screen() {
    let s = screen(0, 0, 1920, 1080);
    let r = snap(A::MoveRight, s, rect(960, 0, 960, 1080));
    assert!(r.x < s.x + s.width, "window moved fully off-screen: {:?}", r);
}

// ---------------------------------------------------------------------------------------------
// Action payloads (the JSON contract between the frontend/hotkey store and Rust)
// ---------------------------------------------------------------------------------------------

#[test]
fn action_payload_round_trips() {
    for action in fixed_layouts()
        .into_iter()
        .map(|(a, _)| a)
        .chain([A::Restore, A::MoveLeft, A::ApplyZone(3), A::ActivateLayout("abc".into())])
    {
        let payload = ActionPayload::try_from(action.clone()).expect("serialize");
        let back = LayoutAction::try_from(payload).expect("deserialize");
        assert_eq!(back, action);
    }
}

#[test]
fn action_payload_uses_kebab_case() {
    let p = ActionPayload::try_from(A::FirstTwoThirds).unwrap();
    assert_eq!(p.action, "first-two-thirds");
    let p = ActionPayload::try_from(A::ApplyZone(4)).unwrap();
    assert_eq!((p.action.as_str(), p.zone_number), ("apply-zone", Some(4)));
}

#[test]
fn action_payload_rejects_bad_input() {
    let bad = |action: &str| ActionPayload { action: action.into(), zone_number: None, layout_id: None };
    assert!(LayoutAction::try_from(bad("not-an-action")).is_err());
    assert!(LayoutAction::try_from(bad("apply-zone")).is_err());
    assert!(LayoutAction::try_from(bad("activate-layout")).is_err());
}
