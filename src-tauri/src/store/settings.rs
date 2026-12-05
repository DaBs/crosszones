//! The application's settings.
//!
//! Loaded once at startup and kept in memory; the backend owns them. The frontend reads
//! and changes them only through the commands below, which save them, apply their
//! side effects (such as starting at login) and emit [`SETTINGS_CHANGED_EVENT`].
//!
//! Stored in `settings.json` with one key per setting, as before.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_store::StoreExt;
use ts_rs::TS;

pub const SETTINGS_STORE_NAME: &str = "settings.json";
pub const SETTINGS_CHANGED_EVENT: &str = "settings-changed";

/// The keys the zone drag modifier can be set to
const MODIFIER_KEYS: [&str; 4] = ["control", "alt", "shift", "super"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(export)]
pub struct Settings {
    pub auto_start: bool,
    pub start_minimized: bool,
    pub close_to_system_tray: bool,
    pub show_layout_activation_notification: bool,
    /// The key to hold while dragging a window to snap it to a zone: "control", "alt",
    /// "shift" or "super". Drag-and-drop to zones is turned off without one.
    pub zone_drag_modifier_key: Option<String>,
    /// When true, show the zone overlay during drag-and-drop (when modifier is held). When false, zones still apply on drop but no visual indicator is shown.
    pub show_zone_drag_overlay: bool,
    /// Opacity of the zone overlay during drag (0.0–1.0)
    pub zone_overlay_opacity: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_start: false,
            start_minimized: false,
            close_to_system_tray: false,
            show_layout_activation_notification: false,
            zone_drag_modifier_key: None,
            show_zone_drag_overlay: true,
            zone_overlay_opacity: 0.25,
        }
    }
}

impl Settings {
    /// Reads settings stored one key per setting. Missing or unreadable values get
    /// their default, so a damaged value doesn't reset the other settings.
    fn from_entries(entries: impl IntoIterator<Item = (String, serde_json::Value)>) -> Self {
        let mut object = match serde_json::to_value(Settings::default()) {
            Ok(serde_json::Value::Object(object)) => object,
            _ => return Settings::default(),
        };
        for (key, value) in entries {
            if !object.contains_key(&key) {
                continue;
            }
            let mut candidate = object.clone();
            candidate.insert(key.clone(), value.clone());
            if serde_json::from_value::<Settings>(candidate.into()).is_ok() {
                object.insert(key, value);
            }
        }
        serde_json::from_value::<Settings>(object.into())
            .unwrap_or_default()
            .normalized()
    }

    /// Brings values into their valid range
    fn normalized(mut self) -> Self {
        self.zone_overlay_opacity = if self.zone_overlay_opacity.is_finite() {
            self.zone_overlay_opacity.clamp(0.0, 1.0)
        } else {
            Settings::default().zone_overlay_opacity
        };
        if let Some(key) = &self.zone_drag_modifier_key {
            if !MODIFIER_KEYS.contains(&key.as_str()) {
                self.zone_drag_modifier_key = None;
            }
        }
        self
    }

    /// Applies changes given as a partial settings object
    fn with_changes(
        &self,
        changes: serde_json::Map<String, serde_json::Value>,
    ) -> Result<Self, String> {
        let mut value = serde_json::to_value(self).map_err(|e| e.to_string())?;
        let object = value.as_object_mut().ok_or("Settings are not an object")?;
        for (key, change) in changes {
            if !object.contains_key(&key) {
                return Err(format!("Unknown setting: {}", key));
            }
            object.insert(key, change);
        }
        let settings: Settings =
            serde_json::from_value(value).map_err(|e| format!("Invalid setting: {}", e))?;
        if let Some(key) = &settings.zone_drag_modifier_key {
            if !MODIFIER_KEYS.contains(&key.as_str()) {
                return Err(format!("Unknown modifier key: {}", key));
            }
        }
        Ok(settings.normalized())
    }
}

/// The settings in memory
struct SettingsState(RwLock<Settings>);

/// Loads the settings. Call once, before anything reads them.
pub fn init(app: &AppHandle) {
    let settings = match app.store(SETTINGS_STORE_NAME) {
        Ok(store) => Settings::from_entries(store.entries()),
        Err(e) => {
            log::error!("Failed to open the settings store, using defaults: {}", e);
            Settings::default()
        }
    };
    app.manage(SettingsState(RwLock::new(settings)));
}

/// The current settings
pub fn current(app: &AppHandle) -> Settings {
    app.try_state::<SettingsState>()
        .map(|state| state.0.read().unwrap().clone())
        .unwrap_or_default()
}

fn save(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let store = app
        .store(SETTINGS_STORE_NAME)
        .map_err(|e| format!("Failed to open the settings store: {}", e))?;
    let value = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    for (key, value) in value.as_object().into_iter().flatten() {
        store.set(key.clone(), value.clone());
    }
    store
        .save()
        .map_err(|e| format!("Failed to save settings: {}", e))
}

/// Starts (or stops starting) the application at login
fn apply_auto_start(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let autolaunch = app.autolaunch();
    let result = if enabled {
        autolaunch.enable()
    } else {
        autolaunch.disable()
    };
    result.map_err(|e| format!("Failed to change starting at login: {}", e))
}

/// Changes the settings: applies side effects, saves, and notifies the frontend.
/// Nothing changes if a step fails.
fn change(
    app: &AppHandle,
    make_settings: impl FnOnce(&Settings) -> Result<Settings, String>,
) -> Result<Settings, String> {
    let state = app.state::<SettingsState>();
    // Held for the whole change, so concurrent changes are applied one after another
    let mut current = state.0.write().unwrap();
    let settings = make_settings(&current)?;

    let auto_start_changed = current.auto_start != settings.auto_start;
    if auto_start_changed {
        apply_auto_start(app, settings.auto_start)?;
    }

    if let Err(e) = save(app, &settings) {
        if auto_start_changed {
            // Undo the change to the system, so it matches the stored setting again
            let _ = apply_auto_start(app, current.auto_start);
        }
        // Put the previous values back in the store
        let _ = save(app, &current);
        return Err(e);
    }

    *current = settings.clone();
    drop(current);

    let _ = app.emit(SETTINGS_CHANGED_EVENT, &settings);
    Ok(settings)
}

/// Makes the system match the stored "start at login" setting
pub fn sync_auto_start(app: &AppHandle) {
    if let Err(e) = apply_auto_start(app, current(app).auto_start) {
        log::warn!("{}", e);
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    current(&app)
}

/// Changes the given settings, for example `{ "auto_start": true }`, and returns all
/// settings
#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    changes: serde_json::Map<String, serde_json::Value>,
) -> Result<Settings, String> {
    change(&app, |current| current.with_changes(changes))
}

/// Restores the default settings and returns them
#[tauri::command]
pub fn reset_settings(app: AppHandle) -> Result<Settings, String> {
    change(&app, |_| Ok(Settings::default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entries(value: serde_json::Value) -> Vec<(String, serde_json::Value)> {
        value.as_object().unwrap().clone().into_iter().collect()
    }

    #[test]
    fn missing_settings_get_their_defaults() {
        let settings = Settings::from_entries(entries(json!({ "start_minimized": true })));
        assert!(settings.start_minimized);
        assert!(settings.show_zone_drag_overlay);
        assert_eq!(settings.zone_overlay_opacity, 0.25);
    }

    #[test]
    fn a_damaged_value_only_resets_that_setting() {
        let settings = Settings::from_entries(entries(json!({
            "start_minimized": true,
            "zone_overlay_opacity": "very",
            "unknown": 3,
        })));
        assert!(settings.start_minimized);
        assert_eq!(settings.zone_overlay_opacity, 0.25);
    }

    #[test]
    fn stored_values_are_brought_into_range() {
        let settings = Settings::from_entries(entries(json!({
            "zone_overlay_opacity": 4.0,
            "zone_drag_modifier_key": "hyper",
        })));
        assert_eq!(settings.zone_overlay_opacity, 1.0);
        assert_eq!(settings.zone_drag_modifier_key, None);
    }

    #[test]
    fn changes_are_validated() {
        let settings = Settings::default();
        let changed = settings
            .with_changes(
                entries(json!({ "zone_drag_modifier_key": "alt" }))
                    .into_iter()
                    .collect(),
            )
            .unwrap();
        assert_eq!(changed.zone_drag_modifier_key.as_deref(), Some("alt"));

        let cleared = changed
            .with_changes(
                entries(json!({ "zone_drag_modifier_key": null }))
                    .into_iter()
                    .collect(),
            )
            .unwrap();
        assert_eq!(cleared.zone_drag_modifier_key, None);

        for invalid in [
            json!({ "zone_drag_modifier_key": "hyper" }),
            json!({ "auto_start": "yes" }),
            json!({ "no_such_setting": true }),
        ] {
            assert!(settings
                .with_changes(entries(invalid).into_iter().collect())
                .is_err());
        }
    }
}
