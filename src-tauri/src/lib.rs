mod autostart;
mod drag_drop;
mod hotkeys;
mod platform;
mod snapping;
mod store;
mod tray;
mod window;
mod zones;

pub fn run() {
    tauri::Builder::default()
        // First, so everything after it can log. Logs go to stdout and to a file in the
        // platform's log directory, so problems can be diagnosed in release builds.
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_macos_permissions::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_user_input::init())
        .invoke_handler(tauri::generate_handler![
            hotkeys::register_hotkey_action,
            hotkeys::unregister_hotkey_action,
            hotkeys::get_all_hotkeys,
            hotkeys::clear_all_hotkeys,
            store::zone_layouts::get_all_zone_layouts,
            store::zone_layouts::save_zone_layout,
            store::zone_layouts::delete_zone_layout,
            store::zone_layouts::get_zone_layout,
            store::zone_layouts::get_active_zone_layout_id,
            store::zone_layouts::set_active_zone_layout_id,
            store::settings::get_settings,
            store::settings::update_settings,
            store::settings::reset_settings,
            zones::zone_layout_editor::get_all_screens,
            zones::zone_layout_editor::create_zone_editor_windows,
            zones::zone_layout_editor::destroy_all_editor_windows,
            zones::zone_layout_editor::close_editor_windows,
            zones::zone_layout_editor::store_editor_zones,
            zones::zone_layout_editor::get_editor_zones,
            zones::zone_layout_editor::get_editor_data,
        ])
        .setup(move |app| {
            // Load stored state before anything reads it
            store::settings::init(app.handle());
            store::zone_layouts::init(app.handle());

            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            hotkeys::setup(app.handle());
            if let Err(e) = tray::setup_tray(app.handle()) {
                log::error!("Failed to create the tray icon: {}", e);
            }
            autostart::setup_autostart(app.handle());

            // Start drag detection
            if let Err(e) = drag_drop::start_drag_detection(app.handle()) {
                log::error!("Failed to start drag detection: {}", e);
            }

            window::window::create_window(app);
            Ok(())
        })
        .on_window_event(window::window_manager::on_window_event)
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
