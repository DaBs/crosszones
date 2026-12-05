use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::sync::Mutex;

use crate::snapping::window_rect::WindowRect;

/// How far (in pixels) a window may be from where we last put it and still be
/// considered untouched. Applications can adjust the size they are given slightly
/// (for example terminals snapping to their character grid).
const UNCHANGED_TOLERANCE: i32 = 8;

/// What we remember about a window we snapped, so it can be restored
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapHistory {
    /// Where the window was before we started snapping it: the target of "Restore"
    pub restore_rect: WindowRect,
    /// Where we last put the window
    pub last_snapped: WindowRect,
}

fn rects_close(a: WindowRect, b: WindowRect) -> bool {
    (a.x - b.x).abs() <= UNCHANGED_TOLERANCE
        && (a.y - b.y).abs() <= UNCHANGED_TOLERANCE
        && (a.width - b.width).abs() <= UNCHANGED_TOLERANCE
        && (a.height - b.height).abs() <= UNCHANGED_TOLERANCE
}

/// The history after snapping a window from `current` to `target`.
///
/// Snapping a window repeatedly keeps the rect from before the first snap, so "Restore"
/// returns the window to where the user had it. If the user moved or resized the window
/// since we last snapped it, its current rect becomes the new restore point.
pub fn history_after_snap(
    history: Option<SnapHistory>,
    current: WindowRect,
    target: WindowRect,
) -> SnapHistory {
    let restore_rect = match history {
        Some(history) if rects_close(history.last_snapped, current) => history.restore_rect,
        _ => current,
    };

    SnapHistory {
        restore_rect,
        last_snapped: target,
    }
}

/// How many windows' histories are kept. Windows close without telling us, so the
/// histories of the windows snapped longest ago are dropped instead.
const MAX_WINDOWS: usize = 256;

/// Snap histories by window id, remembering which window was snapped last
#[derive(Default)]
struct Histories {
    by_window: HashMap<String, SnapHistory>,
    /// Window ids, the most recently snapped last
    order: VecDeque<String>,
}

impl Histories {
    fn get(&self, window_id: &str) -> Option<SnapHistory> {
        self.by_window.get(window_id).copied()
    }

    fn set(&mut self, window_id: &str, history: SnapHistory) {
        self.order.retain(|id| id != window_id);
        self.order.push_back(window_id.to_string());
        self.by_window.insert(window_id.to_string(), history);
        while self.order.len() > MAX_WINDOWS {
            if let Some(oldest) = self.order.pop_front() {
                self.by_window.remove(&oldest);
            }
        }
    }

    fn remove(&mut self, window_id: &str) -> Option<SnapHistory> {
        self.order.retain(|id| id != window_id);
        self.by_window.remove(window_id)
    }
}

static SNAP_HISTORY: LazyLock<Mutex<Histories>> =
    LazyLock::new(|| Mutex::new(Histories::default()));

pub fn get_snap_history(window_id: &str) -> Option<SnapHistory> {
    SNAP_HISTORY.lock().unwrap().get(window_id)
}

pub fn set_snap_history(window_id: &str, history: SnapHistory) {
    SNAP_HISTORY.lock().unwrap().set(window_id, history);
}

pub fn remove_snap_history(window_id: &str) -> Option<SnapHistory> {
    SNAP_HISTORY.lock().unwrap().remove(window_id)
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
    fn first_snap_remembers_the_original_rect() {
        let original = rect(100, 100, 800, 600);
        let history = history_after_snap(None, original, rect(0, 0, 960, 1080));
        assert_eq!(history.restore_rect, original);
        assert_eq!(history.last_snapped, rect(0, 0, 960, 1080));
    }

    #[test]
    fn repeated_snaps_keep_the_original_rect() {
        let original = rect(100, 100, 800, 600);
        let history = history_after_snap(None, original, rect(0, 0, 960, 1080));
        let history = history_after_snap(
            Some(history),
            rect(0, 0, 960, 1080),
            rect(960, 0, 960, 1080),
        );
        // Small adjustments by the application don't count as user changes
        let history = history_after_snap(
            Some(history),
            rect(960, 0, 958, 1078),
            rect(0, 0, 1920, 1080),
        );
        assert_eq!(history.restore_rect, original);
    }

    #[test]
    fn user_move_since_the_last_snap_becomes_the_restore_point() {
        let history = history_after_snap(None, rect(100, 100, 800, 600), rect(0, 0, 960, 1080));
        let moved = rect(300, 200, 700, 500);
        let history = history_after_snap(Some(history), moved, rect(960, 0, 960, 1080));
        assert_eq!(history.restore_rect, moved);
    }

    #[test]
    fn only_the_most_recently_snapped_windows_are_kept() {
        let history = history_after_snap(None, rect(0, 0, 10, 10), rect(0, 0, 20, 20));
        let mut histories = Histories::default();
        for window in 0..MAX_WINDOWS + 10 {
            histories.set(&window.to_string(), history);
        }
        // Snapping the oldest window again keeps it
        histories.set("10", history);
        histories.set("extra", history);

        assert_eq!(histories.by_window.len(), MAX_WINDOWS);
        assert!(histories.get("0").is_none());
        assert!(histories.get("10").is_some());
        assert!(histories.get("11").is_none());
        assert!(histories.get("extra").is_some());
        assert_eq!(histories.remove("extra"), Some(history));
        assert_eq!(histories.order.len(), histories.by_window.len());
    }
}
