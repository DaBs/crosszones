use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager,
};

use crate::window::PRIMARY_WINDOW_NAME;

fn show_main_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window(PRIMARY_WINDOW_NAME) else {
        log::warn!("The main window doesn't exist");
        return;
    };
    let _ = window.show();
    let _ = window.set_focus();
}

pub fn setup_tray(app_handle: &tauri::AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app_handle, "open", "Open", true, None::<&str>)?;
    let quit = MenuItem::with_id(app_handle, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app_handle, &[&open, &quit])?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("CrossZones")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app_handle.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app_handle)?;
    Ok(())
}
