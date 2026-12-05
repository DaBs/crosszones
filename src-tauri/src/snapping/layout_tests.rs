//! Table-driven tests for every fixed layout, the action JSON contract and zone hit-testing.
//!
//! Multi-monitor edge cases, constraints and snap history are covered next to the code in
//! `geometry.rs` and `window_state.rs`. These tests complement them and run identically on
//! Windows, macOS and Linux.

use crate::snapping::action::{
    parse_stored_action, serialize_stored_action, LayoutAction as A,
};
use crate::snapping::geometry::{
    constrain_to_screen, relative_target_rect, to_absolute, to_screen_relative, ScreenDimensions,
};
use crate::snapping::window_rect::WindowRect;
use crate::store::zone_layouts::{Zone, ZoneLayout};

fn rect(x: i32, y: i32, width: i32, height: i32) -> WindowRect {
    WindowRect { x, y, width, height }
}

fn screen(x: i32, y: i32, width: i32, height: i32) -> ScreenDimensions {
    ScreenDimensions { x, y, width, height }
}

/// Mirrors how `common::calculate_window_rect` combines the geometry helpers.
fn snap(action: A, s: ScreenDimensions, current: WindowRect) -> Option<WindowRect> {
    relative_target_rect(&action, s, to_screen_relative(current, s), None)
        .map(|r| constrain_to_screen(to_absolute(r, s), s))
}

/// Expected rects for a 1920x1080 work area, relative to the screen origin.
fn fixed_layouts() -> Vec<(A, WindowRect)> {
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

/// Every fixed layout lands on the window's own screen: primary, a monitor to the left
/// (negative origin), a monitor to the right, and a work area below a top taskbar.
#[test]
fn every_fixed_layout_on_every_screen_arrangement() {
    for s in [
        screen(0, 0, 1920, 1080),
        screen(-1920, 0, 1920, 1080),
        screen(1920, 0, 1920, 1080),
        screen(0, 40, 1920, 1080),
    ] {
        let current = rect(s.x + 100, s.y + 100, 800, 600);
        for (action, expected) in fixed_layouts() {
            let expected = rect(expected.x + s.x, expected.y + s.y, expected.width, expected.height);
            assert_eq!(snap(action.clone(), s, current), Some(expected), "{:?} on {:?}", action, s);
        }
    }
}

#[test]
fn odd_sized_screen_halves_do_not_overlap() {
    let s = screen(0, 0, 1921, 1081);
    let left = snap(A::LeftHalf, s, rect(0, 0, 100, 100)).unwrap();
    let right = snap(A::RightHalf, s, rect(0, 0, 100, 100)).unwrap();
    assert!(left.x + left.width <= right.x, "{:?} overlaps {:?}", left, right);
}

// ---------------------------------------------------------------------------------------------
// Actions (the JSON contract between the frontend/hotkey store and Rust)
// ---------------------------------------------------------------------------------------------

#[test]
fn action_payload_round_trips() {
    for action in fixed_layouts().into_iter().map(|(a, _)| a).chain([
        A::Restore,
        A::MoveLeft,
        A::ApplyZone { zone_number: 3 },
        A::ActivateLayout { layout_id: "abc".into() },
    ]) {
        let stored = serialize_stored_action(&action).expect("serialize");
        let back = parse_stored_action(&serde_json::Value::String(stored)).expect("deserialize");
        assert_eq!(back.action, action);
    }
}

#[test]
fn action_payload_uses_kebab_case() {
    assert_eq!(A::FirstTwoThirds.name(), "first-two-thirds");
    let value = serde_json::to_value(A::ApplyZone { zone_number: 4 }).unwrap();
    assert_eq!(value, serde_json::json!({ "action": "apply-zone", "zone_number": 4 }));
}

#[test]
fn action_payload_rejects_bad_input() {
    let bad = |action: &str| serde_json::from_value::<A>(serde_json::json!({ "action": action }));
    assert!(bad("not-an-action").is_err());
    assert!(bad("apply-zone").is_err());
    assert!(bad("activate-layout").is_err());
}

// ---------------------------------------------------------------------------------------------
// Zone hit-testing (which zone a dragged window is dropped on)
// ---------------------------------------------------------------------------------------------

fn zone(number: u32, x: f64, y: f64, width: f64, height: f64) -> Zone {
    Zone { id: format!("z{number}"), x, y, width, height, number }
}

#[test]
fn zone_hit_testing_uses_global_coordinates() {
    let layout = ZoneLayout {
        id: "layout".into(),
        name: "Two columns".into(),
        zones: vec![zone(1, 0.0, 0.0, 50.0, 100.0), zone(2, 50.0, 0.0, 50.0, 100.0)],
        screen_width: None,
        screen_height: None,
    };
    let hit = |x, y, s| layout.get_zone_at_position(x, y, s).map(|z| z.number);

    let primary = screen(0, 0, 1920, 1080);
    assert_eq!(hit(100, 500, primary), Some(1));
    assert_eq!(hit(1500, 500, primary), Some(2));
    assert_eq!(hit(3000, 500, primary), None);

    let right = screen(1920, 0, 1920, 1080);
    assert_eq!(hit(2000, 500, right), Some(1));
    assert_eq!(hit(3500, 500, right), Some(2));

    let left = screen(-1920, 0, 1920, 1080);
    assert_eq!(hit(-1800, 500, left), Some(1));
    assert_eq!(hit(-100, 500, left), Some(2));
}
