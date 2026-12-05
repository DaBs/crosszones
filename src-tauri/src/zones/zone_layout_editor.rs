use crate::drag_drop::overlay::place_window;
use crate::snapping::common::ScreenDimensions;
use crate::store::zone_layouts::Zone;
use display_info::DisplayInfo;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use tauri::{Emitter, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// The open zone editor: one window per screen, all editing the same zones
#[derive(Default)]
struct EditorSession {
    /// Incremented whenever the editor is closed, so windows that are still being
    /// created for a closed editor are destroyed instead of left open
    generation: u64,
    windows: HashMap<String, WebviewWindow>,
    /// The data each editor window loads, by window label
    data: HashMap<String, serde_json::Value>,
    /// The latest zones from the editor
    zones: Vec<Zone>,
    /// Incremented whenever the zones change, so editor windows can tell which of the
    /// updates they receive is the latest
    revision: u64,
}

/// Sent to the editor windows (and the layout details screen) when the zones change
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ZonesUpdate<'a> {
    zones: &'a [Zone],
    revision: u64,
    /// The label of the editor window that made the change
    source: &'a str,
    /// The source window's identifier for the change
    request_id: u64,
}

impl EditorSession {
    /// Destroys the editor windows, including any that are still being created
    fn close(&mut self) {
        self.generation += 1;
        for (_label, window) in self.windows.drain() {
            let _ = window.destroy();
        }
        self.data.clear();
    }

    fn is_open_in(&self, window: &WebviewWindow) -> bool {
        self.data.contains_key(window.label())
    }
}

static EDITOR: LazyLock<Mutex<EditorSession>> = LazyLock::new(|| Mutex::new(EditorSession::default()));

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export)]
pub struct ScreenInfo {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub id: String,
}

#[tauri::command]
pub fn get_all_screens() -> Result<Vec<ScreenInfo>, String> {
    let screens = DisplayInfo::all().map_err(|e| format!("Failed to get screens: {}", e))?;

    Ok(screens
        .into_iter()
        .enumerate()
        .map(|(idx, screen)| ScreenInfo {
            x: screen.x,
            y: screen.y,
            width: screen.width,
            height: screen.height,
            id: format!("screen-{}", idx),
        })
        .collect())
}

#[tauri::command]
pub fn create_zone_editor_windows(
    app: tauri::AppHandle,
    layout_id: String,
    layout_name: String,
    zones: Vec<Zone>,
) -> Result<(), String> {
    let screens = DisplayInfo::all().map_err(|e| format!("Failed to get screens: {}", e))?;

    let mut session = EDITOR.lock().unwrap();

    // Close an editor that is already open. This starts a new editing session, so it
    // doesn't notify listeners that the editor was closed.
    session.close();
    session.zones = zones.clone();
    session.revision = 0;
    let generation = session.generation;

    for (screen_idx, screen) in screens.iter().enumerate() {
        let window_label = format!("zone-editor-{}", screen_idx);
        // Each window fetches its data when it loads (get_editor_data)
        session.data.insert(
            window_label,
            serde_json::json!({
                "layoutId": layout_id,
                "layoutName": layout_name,
                "screen": {
                    "x": screen.x,
                    "y": screen.y,
                    "width": screen.width,
                    "height": screen.height,
                    "id": format!("screen-{}", screen_idx),
                }
            }),
        );
    }
    drop(session);

    for (screen_idx, screen) in screens.into_iter().enumerate() {
        let app_handle = app.clone();
        let layout_name_clone = layout_name.clone();
        let window_label = format!("zone-editor-{}", screen_idx);
        let screen = ScreenDimensions {
            x: screen.x,
            y: screen.y,
            width: screen.width as i32,
            height: screen.height as i32,
        };

        // Windows are created from other threads: creating them while handling a
        // synchronous command can deadlock on Windows
        std::thread::spawn(move || {
            let mut window_builder = WebviewWindowBuilder::new(
                &app_handle,
                &window_label,
                WebviewUrl::App("index.html#/zone-editor".into()),
            )
            .title(&format!("Zone Editor - {}", layout_name_clone))
            .inner_size(screen.width as f64, screen.height as f64)
            .position(screen.x as f64, screen.y as f64)
            .visible(false) // Shown once placed on its screen
            .resizable(false)
            .decorations(false)
            .skip_taskbar(true)
            .closable(true)
            .focused(screen_idx == 0);

            if app_handle.config().app.macos_private_api || cfg!(target_os = "windows") {
                window_builder = window_builder.transparent(true);
            }

            let window = match window_builder.build() {
                Ok(window) => window,
                Err(e) => {
                    eprintln!("Failed to create zone editor window: {}", e);
                    return;
                }
            };

            {
                let mut session = EDITOR.lock().unwrap();
                // The editor was closed (or reopened) while this window was being created
                if session.generation != generation {
                    drop(session);
                    let _ = window.destroy();
                    return;
                }
                session.windows.insert(window_label, window.clone());
            }

            // The builder's size and position are logical units, but on Windows the
            // screen bounds are physical pixels, so place the window explicitly
            place_window(&window, screen);
            let _ = window.show();
            if screen_idx == 0 {
                let _ = window.set_focus();
            }
        });
    }

    Ok(())
}

/// The data for the editor window that calls this, or None if the editor is closed.
///
/// It holds the current zones, which other editor windows may already have changed.
#[tauri::command]
pub fn get_editor_data(webview_window: WebviewWindow) -> Option<serde_json::Value> {
    let session = EDITOR.lock().unwrap();
    let mut data = session.data.get(webview_window.label())?.clone();
    if let Some(object) = data.as_object_mut() {
        object.insert("windowLabel".into(), webview_window.label().into());
        object.insert("zones".into(), serde_json::to_value(&session.zones).ok()?);
        object.insert("revision".into(), session.revision.into());
    }
    Some(data)
}

#[tauri::command]
pub fn destroy_all_editor_windows(app: tauri::AppHandle) -> Result<(), String> {
    EDITOR.lock().unwrap().close();

    let _ = app.emit("editor-closed", &serde_json::json!({}));
    Ok(())
}

/// Stores the zones of an editor window and shares them with the other editor windows
/// and the layout details screen.
///
/// `request_id` identifies the change for the window that made it: it is sent back with
/// the update, so the window can recognise its own changes.
#[tauri::command]
pub fn store_editor_zones(
    app: tauri::AppHandle,
    webview_window: WebviewWindow,
    zones: Vec<Zone>,
    request_id: Option<u64>,
) -> Result<(), String> {
    let mut session = EDITOR.lock().unwrap();
    // Ignore editor windows of a closed editor, and windows whose zones haven't
    // loaded yet (the editor always has at least one zone)
    if zones.is_empty() || !session.is_open_in(&webview_window) {
        return Ok(());
    }
    session.zones = zones;
    session.revision += 1;

    // Notify while holding the lock, so updates are sent in revision order
    let _ = app.emit(
        "zones-updated",
        ZonesUpdate {
            zones: &session.zones,
            revision: session.revision,
            source: webview_window.label(),
            request_id: request_id.unwrap_or(0),
        },
    );

    Ok(())
}

#[tauri::command]
pub fn close_editor_windows(
    app: tauri::AppHandle,
    webview_window: WebviewWindow,
    zones: Vec<Zone>,
) -> Result<(), String> {
    // Store zones before closing
    store_editor_zones(app.clone(), webview_window, zones, None)?;

    // Close all windows
    destroy_all_editor_windows(app.clone())
}

#[tauri::command]
pub fn get_editor_zones() -> Result<Vec<Zone>, String> {
    Ok(EDITOR.lock().unwrap().zones.clone())
}
