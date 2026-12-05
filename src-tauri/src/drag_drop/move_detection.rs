use crate::snapping::window_rect::WindowRect;

/// Detects whether a window is being moved (dragged) while the mouse button is held.
///
/// A click, a text selection or any other drag inside a window must not be treated as
/// a window drag, so instead of looking at the mouse we look at the window itself:
/// it is being moved once its origin changes while its size stays the same.
///
/// A size change resets the baseline instead of counting as a move. That covers
/// resizing from an edge, and also maximized or snapped windows that are restored to
/// their previous size when the user starts dragging them: the next observed position
/// change, at the restored size, is then detected as a move.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveDetector {
    baseline: Option<WindowRect>,
}

impl MoveDetector {
    pub fn new(initial: Option<WindowRect>) -> Self {
        Self { baseline: initial }
    }

    /// Records the window's current rect. Returns true if the window has moved since
    /// the baseline.
    pub fn observe(&mut self, rect: WindowRect) -> bool {
        match self.baseline {
            Some(baseline) if baseline.width == rect.width && baseline.height == rect.height => {
                baseline.x != rect.x || baseline.y != rect.y
            }
            _ => {
                self.baseline = Some(rect);
                false
            }
        }
    }
}

/// Whether a window was moved between two rects observed without anything in between,
/// for example when a window is only moved once the mouse button is released.
///
/// Resizing a window keeps at least one of its horizontal edges and one of its vertical
/// edges where they were, while moving it (even if it is restored to a different size
/// as it is dragged) changes all the edges along the direction of the move.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))] // Only Windows has outline dragging
pub fn moved_between(start: WindowRect, end: WindowRect) -> bool {
    if start.x == end.x && start.y == end.y {
        return false;
    }
    let kept_horizontal_edge = start.x == end.x || start.x + start.width == end.x + end.width;
    let kept_vertical_edge = start.y == end.y || start.y + start.height == end.y + end.height;
    !(kept_horizontal_edge && kept_vertical_edge)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: i32, height: i32) -> WindowRect {
        WindowRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn unchanged_window_is_not_moved() {
        let mut detector = MoveDetector::new(Some(rect(10, 10, 800, 600)));
        assert!(!detector.observe(rect(10, 10, 800, 600)));
        assert!(!detector.observe(rect(10, 10, 800, 600)));
    }

    #[test]
    fn moved_window_is_detected() {
        let mut detector = MoveDetector::new(Some(rect(10, 10, 800, 600)));
        assert!(detector.observe(rect(15, 12, 800, 600)));
    }

    #[test]
    fn resizing_is_not_a_move() {
        let mut detector = MoveDetector::new(Some(rect(10, 10, 800, 600)));
        // Resizing from the top-left corner changes both origin and size
        assert!(!detector.observe(rect(5, 5, 805, 605)));
        assert!(!detector.observe(rect(0, 0, 810, 610)));
    }

    #[test]
    fn restored_window_is_detected_once_it_moves() {
        // A maximized window is restored to a smaller size when dragging starts
        let mut detector = MoveDetector::new(Some(rect(0, 0, 1920, 1080)));
        assert!(!detector.observe(rect(400, 0, 800, 600)));
        assert!(detector.observe(rect(420, 10, 800, 600)));
    }

    #[test]
    fn no_baseline_starts_one() {
        let mut detector = MoveDetector::new(None);
        assert!(!detector.observe(rect(10, 10, 800, 600)));
        assert!(detector.observe(rect(20, 10, 800, 600)));
    }

    #[test]
    fn moves_between_two_observations() {
        let start = rect(100, 100, 800, 600);
        // Moved, at the same size
        assert!(moved_between(start, rect(300, 200, 800, 600)));
        assert!(moved_between(start, rect(300, 100, 800, 600)));
        assert!(moved_between(start, rect(100, 50, 800, 600)));
        // Restored from maximized and moved
        assert!(moved_between(rect(-8, -8, 1936, 1056), rect(400, 300, 800, 600)));
    }

    #[test]
    fn resizes_and_clicks_are_not_moves_between_two_observations() {
        let start = rect(100, 100, 800, 600);
        assert!(!moved_between(start, start));
        // Resized from the left edge, the top edge, and the top-left corner
        assert!(!moved_between(start, rect(50, 100, 850, 600)));
        assert!(!moved_between(start, rect(100, 40, 800, 660)));
        assert!(!moved_between(start, rect(50, 40, 850, 660)));
        // Resized from the right or bottom edge
        assert!(!moved_between(start, rect(100, 100, 900, 700)));
    }
}
