use std::str::FromStr;

use crate::snapping::action::{
    parse_stored_action, serialize_stored_action, ActionPayload, LayoutAction,
};
use crate::snapping::snap_window;
use crate::store::hotkeys::HOTKEYS_STORE_NAME;
use crate::store::settings::SettingsStore;
use crate::store::zone_layouts;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_store::StoreExt;
use tauri::Emitter;

fn open_store(
    app: &tauri::AppHandle,
) -> Result<std::sync::Arc<tauri_plugin_store::Store<tauri::Wry>>, String> {
    app.store(HOTKEYS_STORE_NAME)
        .map_err(|e| format!("Failed to open hotkeys store: {}", e))
}

/// Registers all stored hotkeys, and rewrites actions stored by older versions
/// (plain action names) in the current format. Invalid entries are reported and skipped.
pub fn load_hotkeys(app: tauri::AppHandle) {
    let store = match open_store(&app) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };

    let mut migrated = false;

    for (shortcut_str, value) in store.entries() {
        let shortcut = match Shortcut::from_str(&shortcut_str) {
            Ok(shortcut) => shortcut,
            Err(e) => {
                eprintln!("Skipping invalid stored hotkey {}: {}", shortcut_str, e);
                continue;
            }
        };

        let stored = match parse_stored_action(&value) {
            Ok(stored) => stored,
            Err(e) => {
                eprintln!("Skipping hotkey {}: {}", shortcut_str, e);
                continue;
            }
        };

        if stored.is_legacy {
            match serialize_stored_action(stored.action) {
                Ok(action_str) => {
                    store.set(shortcut_str.clone(), action_str);
                    migrated = true;
                }
                Err(e) => eprintln!("Failed to migrate hotkey {}: {}", shortcut_str, e),
            }
        }

        if let Err(e) = app.global_shortcut().register(shortcut) {
            eprintln!("Failed to register hotkey {}: {}", shortcut_str, e);
        }
    }

    if migrated {
        if let Err(e) = store.save() {
            eprintln!("Failed to save migrated hotkeys: {}", e);
        }
    }
}

fn handle_hotkey(app: &tauri::AppHandle, hotkey: &Shortcut) -> Result<(), String> {
    let store = open_store(app)?;

    let Some(value) = store.get(hotkey.to_string()) else {
        return Ok(());
    };
    let layout_action = parse_stored_action(&value)?.action;

    // Handle ActivateLayout action separately
    match &layout_action {
        LayoutAction::ActivateLayout(layout_id) => {
            let _ = zone_layouts::set_active_zone_layout_id(
                app.clone(),
                Some(layout_id.clone()),
            );

            // Emit event to notify frontend of layout activation
            let _ = app.emit("active-layout-changed", layout_id.clone());

            // Show notification if enabled
            let settings_store = SettingsStore::new(app);
            if let Ok(store) = settings_store {
                if let Ok(true) = store.get_show_layout_activation_notification() {
                    // Get layout name for notification
                    if let Ok(Some(layout)) = zone_layouts::get_zone_layout(app.clone(), layout_id.clone()) {
                        let _ = app.notification().builder()
                            .title("Zone Layout Activated")
                            .body(&format!("Active layout: {}", layout.name))
                            .show();
                    }
                }
            }
        }
        _ => {
            snap_window(layout_action, Some(app.clone()))?;
        }
    }

    Ok(())
}

pub fn setup(app_handle: &tauri::AppHandle) {
    let _ = app_handle.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(move |app, hotkey, event| {
                if event.state() != ShortcutState::Pressed {
                    return;
                }
                if let Err(e) = handle_hotkey(app, hotkey) {
                    eprintln!("Failed to handle hotkey {}: {}", hotkey, e);
                }
            })
            .build(),
    );

    load_hotkeys(app_handle.clone());
}

/// Assigns a shortcut to an action, replacing the action's previous shortcut.
///
/// Fails, without changing anything, if the shortcut is already assigned to another
/// action or can't be registered.
#[tauri::command]
pub fn register_hotkey_action(
    app: tauri::AppHandle,
    shortcut: String,
    action: ActionPayload,
) -> Result<(), String> {
    let shortcut = Shortcut::from_str(&shortcut).map_err(|e| e.to_string())?;
    let layout_action: LayoutAction = action.try_into()?;
    let action_str = serialize_stored_action(layout_action.clone())?;
    let shortcut_key = shortcut.to_string();

    let shortcut_manager = app.global_shortcut();
    let store = open_store(&app)?;

    // Don't take a shortcut away from another action
    if let Some(existing) = store.get(&shortcut_key) {
        match parse_stored_action(&existing) {
            // Already assigned to this action: still remove any other shortcut it has
            Ok(stored) if stored.action == layout_action => {}
            Ok(stored) => {
                let payload: Result<ActionPayload, String> = stored.action.try_into();
                let name = payload.map(|p| p.action).unwrap_or_default();
                return Err(format!("This shortcut is already assigned to \"{}\"", name));
            }
            // An unreadable entry doesn't belong to any action: it can be replaced
            Err(_) => {}
        }
    }

    // Register first, so a failure (for example a shortcut taken by another application)
    // leaves the current assignment untouched
    if !shortcut_manager.is_registered(shortcut) {
        shortcut_manager.register(shortcut).map_err(|e| e.to_string())?;
    }

    // Remove the action's previous shortcut(s)
    for (other_key, value) in store.entries() {
        if other_key == shortcut_key {
            continue;
        }
        if matches!(parse_stored_action(&value), Ok(stored) if stored.action == layout_action) {
            store.delete(&other_key);
            if let Ok(other_shortcut) = Shortcut::from_str(&other_key) {
                let _ = shortcut_manager.unregister(other_shortcut);
            }
        }
    }

    store.set(shortcut_key, action_str);
    store.save().map_err(|e| e.to_string())?;

    Ok(())
}

/// Removes every shortcut assigned to an action
pub fn remove_hotkeys_for_action(app: &tauri::AppHandle, action: &LayoutAction) -> Result<(), String> {
    let shortcut_manager = app.global_shortcut();
    let store = open_store(app)?;

    let mut changed = false;
    let mut result = Ok(());
    for (shortcut_key, value) in store.entries() {
        if matches!(parse_stored_action(&value), Ok(stored) if &stored.action == action) {
            // Keep the entry if the shortcut can't be unregistered, so removing it can
            // be retried
            if let Ok(shortcut) = Shortcut::from_str(&shortcut_key) {
                if shortcut_manager.is_registered(shortcut) {
                    if let Err(e) = shortcut_manager.unregister(shortcut) {
                        result = Err(e.to_string());
                        continue;
                    }
                }
            }
            store.delete(&shortcut_key);
            changed = true;
        }
    }

    if changed {
        store.save().map_err(|e| e.to_string())?;
    }

    result
}

#[tauri::command]
pub fn unregister_hotkey_action(app: tauri::AppHandle, action: ActionPayload) -> Result<(), String> {
    let layout_action: LayoutAction = action.try_into()?;
    remove_hotkeys_for_action(&app, &layout_action)
}

#[tauri::command]
pub fn get_all_hotkeys(app: tauri::AppHandle) -> Result<Vec<(String, String)>, String> {
    let store = open_store(&app)?;

    // Return actions in the current format, which is what the frontend compares against
    let hotkeys = store
        .entries()
        .into_iter()
        .filter_map(|(shortcut, value)| {
            let stored = parse_stored_action(&value).ok()?;
            let action_str = serialize_stored_action(stored.action).ok()?;
            Some((shortcut, action_str))
        })
        .collect();

    Ok(hotkeys)
}

#[tauri::command]
pub fn clear_all_hotkeys(app: tauri::AppHandle) -> Result<(), String> {
    let shortcut_manager = app.global_shortcut();
    let store = open_store(&app)?;

    // Get all shortcuts before clearing
    let entries = store.entries();

    // Unregister all shortcuts and delete from store
    for (shortcut_str, _) in entries.iter() {
        // Unregister the shortcut
        if let Ok(shortcut) = Shortcut::try_from(shortcut_str.clone()) {
            let _ = shortcut_manager.unregister(shortcut);
        }
    }

    // Clear the store
    store.clear();
    store.save().map_err(|e| e.to_string())?;

    Ok(())
}
