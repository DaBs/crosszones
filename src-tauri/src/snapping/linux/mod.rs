use super::action::LayoutAction;

// TODO: Implement Linux window snapping (X11/Wayland). Stubbed so the crate builds and the
// platform-independent tests can run on Linux.
pub fn snap_window(
    _action: LayoutAction,
    _app_handle: Option<tauri::AppHandle>,
) -> Result<(), String> {
    Err("Window snapping is not yet supported on Linux".to_string())
}
