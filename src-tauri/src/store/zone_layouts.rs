//! The zone layouts, and which one is active.
//!
//! Loaded once at startup and kept in memory; every change is saved right away.
//! Stored in `zone_layouts.json` under "layouts" and "active_layout_id", as before.

use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use ts_rs::TS;

use crate::snapping::action::LayoutAction;
use crate::snapping::common::ScreenDimensions;

pub const ZONE_LAYOUTS_STORE_NAME: &str = "zone_layouts.json";
pub const ACTIVE_LAYOUT_CHANGED_EVENT: &str = "active-layout-changed";

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Zone {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub number: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ZoneLayout {
    pub id: String,
    pub name: String,
    pub zones: Vec<Zone>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "screenWidth")]
    pub screen_width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "screenHeight")]
    pub screen_height: Option<u32>,
}

impl ZoneLayout {
    pub fn get_zone_at_position(&self, x: i32, y: i32, screen: ScreenDimensions) -> Option<&Zone> {
        // Convert screen coordinates to percentage (0-100)
        let x_percent = ((x - screen.x) as f64 / screen.width as f64) * 100.0;
        let y_percent = ((y - screen.y) as f64 / screen.height as f64) * 100.0;

        // Find zone containing this position
        self.zones.iter().find(|zone| {
            x_percent >= zone.x
                && x_percent <= zone.x + zone.width
                && y_percent >= zone.y
                && y_percent <= zone.y + zone.height
        })
    }
}
#[derive(Debug, Clone, Default)]
struct ZoneLayouts {
    layouts: Vec<ZoneLayout>,
    active_layout_id: Option<String>,
}

struct ZoneLayoutsState(RwLock<ZoneLayouts>);

const LAYOUTS_KEY: &str = "layouts";
const ACTIVE_LAYOUT_KEY: &str = "active_layout_id";

/// Loads the zone layouts. Call once, before anything reads them.
pub fn init(app: &AppHandle) {
    let mut data = ZoneLayouts::default();
    match app.store(ZONE_LAYOUTS_STORE_NAME) {
        Ok(store) => {
            if let Some(value) = store.get(LAYOUTS_KEY) {
                match serde_json::from_value(value) {
                    Ok(layouts) => data.layouts = layouts,
                    // Keep the file as it is: it is only rewritten when a layout changes
                    Err(e) => log::error!("Failed to read the zone layouts: {}", e),
                }
            }
            data.active_layout_id = store
                .get(ACTIVE_LAYOUT_KEY)
                .and_then(|value| serde_json::from_value(value).ok());
        }
        Err(e) => log::error!("Failed to open the zone layouts store: {}", e),
    }
    app.manage(ZoneLayoutsState(RwLock::new(data)));
}

fn read<T>(app: &AppHandle, f: impl FnOnce(&ZoneLayouts) -> T) -> T {
    let state = app.state::<ZoneLayoutsState>();
    let data = state.0.read().unwrap();
    f(&data)
}

/// Changes the layouts and saves them. Nothing changes if saving fails.
fn update(app: &AppHandle, f: impl FnOnce(&mut ZoneLayouts)) -> Result<(), String> {
    let state = app.state::<ZoneLayoutsState>();
    let mut data = state.0.write().unwrap();
    let mut changed = data.clone();
    f(&mut changed);

    let store = app
        .store(ZONE_LAYOUTS_STORE_NAME)
        .map_err(|e| format!("Failed to open the zone layouts store: {}", e))?;
    let layouts = serde_json::to_value(&changed.layouts)
        .map_err(|e| format!("Failed to serialize layouts: {}", e))?;
    store.set(LAYOUTS_KEY, layouts);
    match &changed.active_layout_id {
        Some(id) => store.set(ACTIVE_LAYOUT_KEY, id.clone()),
        None => {
            store.delete(ACTIVE_LAYOUT_KEY);
        }
    }
    if let Err(e) = store.save() {
        // Put the previous values back in the store
        if let Ok(layouts) = serde_json::to_value(&data.layouts) {
            store.set(LAYOUTS_KEY, layouts);
        }
        match &data.active_layout_id {
            Some(id) => store.set(ACTIVE_LAYOUT_KEY, id.clone()),
            None => {
                store.delete(ACTIVE_LAYOUT_KEY);
            }
        }
        return Err(format!("Failed to save zone layouts: {}", e));
    }

    *data = changed;
    Ok(())
}

/// The active zone layout, if one is active and exists
pub fn active_zone_layout(app: &AppHandle) -> Option<ZoneLayout> {
    read(app, |data| {
        let id = data.active_layout_id.as_ref()?;
        data.layouts.iter().find(|layout| &layout.id == id).cloned()
    })
}

#[tauri::command]
pub fn get_all_zone_layouts(app: AppHandle) -> Vec<ZoneLayout> {
    read(&app, |data| data.layouts.clone())
}

#[tauri::command]
pub fn save_zone_layout(app: AppHandle, layout: ZoneLayout) -> Result<(), String> {
    update(&app, |data| {
        match data.layouts.iter_mut().find(|l| l.id == layout.id) {
            Some(existing) => *existing = layout,
            None => data.layouts.push(layout),
        }
    })
}

#[tauri::command]
pub fn delete_zone_layout(app: AppHandle, layout_id: String) -> Result<(), String> {
    let was_active = read(&app, |data| {
        data.active_layout_id.as_deref() == Some(layout_id.as_str())
    });

    // Don't leave the deleted layout active
    update(&app, |data| {
        data.layouts.retain(|l| l.id != layout_id);
        if was_active {
            data.active_layout_id = None;
        }
    })?;
    if was_active {
        let _ = app.emit(ACTIVE_LAYOUT_CHANGED_EVENT, None::<String>);
    }

    // Nor a shortcut that activates it
    crate::hotkeys::remove_hotkeys_for_action(&app, &LayoutAction::ActivateLayout { layout_id })
}

#[tauri::command]
pub fn get_zone_layout(app: AppHandle, layout_id: String) -> Option<ZoneLayout> {
    read(&app, |data| {
        data.layouts.iter().find(|l| l.id == layout_id).cloned()
    })
}

#[tauri::command]
pub fn get_active_zone_layout_id(app: AppHandle) -> Option<String> {
    read(&app, |data| data.active_layout_id.clone())
}

/// Activates a layout (or none), and notifies the frontend
#[tauri::command]
pub fn set_active_zone_layout_id(app: AppHandle, layout_id: Option<String>) -> Result<(), String> {
    update(&app, |data| data.active_layout_id = layout_id.clone())?;
    let _ = app.emit(ACTIVE_LAYOUT_CHANGED_EVENT, layout_id);
    Ok(())
}
