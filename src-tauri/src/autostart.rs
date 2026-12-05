use tauri_plugin_autostart::MacosLauncher;

use crate::store::settings;

pub fn setup_autostart(app_handle: &tauri::AppHandle) {
    if let Err(e) = app_handle.plugin(tauri_plugin_autostart::init(
        MacosLauncher::LaunchAgent,
        None,
    )) {
        log::error!("Failed to set up starting at login: {}", e);
        return;
    }
    // The setting is the source of truth: make the system match it
    settings::sync_auto_start(app_handle);
}
