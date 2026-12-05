use tauri::AppHandle;

/// Drag-and-drop to zones is not implemented on Linux yet
pub fn start_drag_detection(_app_handle: &AppHandle) -> Result<(), String> {
    Ok(())
}
