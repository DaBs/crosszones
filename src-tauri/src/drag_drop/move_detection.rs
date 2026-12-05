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
}
