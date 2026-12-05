use super::action::LayoutAction;

/// Snapping is not implemented on Linux yet
pub fn snap_window(_action: LayoutAction, _app_handle: Option<tauri::AppHandle>) -> Result<(), String> {
    Err("Window snapping is not supported on Linux yet".to_string())
}
