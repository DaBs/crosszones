use crate::store::settings::SettingsStore;
use crate::store::zone_layouts::ZoneLayout;
use crate::snapping::common::ScreenDimensions;
use display_info::DisplayInfo;
use serde_json;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::Mutex;
#[cfg(not(target_os = "windows"))]
use tauri::{LogicalPosition, LogicalSize};
#[cfg(target_os = "windows")]
use tauri::{PhysicalPosition, PhysicalSize};
use tauri::{Emitter, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use base64::{engine::general_purpose::URL_SAFE, Engine as _};

static OVERLAY_WINDOWS: LazyLock<Mutex<HashMap<String, WebviewWindow>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Moves and sizes a window to cover the given screen area.
///
/// Screen dimensions are physical pixels on Windows (from the monitor APIs) and points
/// on macOS, so they are applied in the matching unit. The window builder's size and
/// position are always logical, which is wrong on Windows at display scaling above 100%.
pub(crate) fn place_window(window: &WebviewWindow, screen: ScreenDimensions) {
    #[cfg(target_os = "windows")]
    {
        let _ = window.set_position(PhysicalPosition::new(screen.x, screen.y));
        let _ = window.set_size(PhysicalSize::new(
            screen.width.max(1) as u32,
            screen.height.max(1) as u32,
        ));
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = window.set_position(LogicalPosition::new(screen.x as f64, screen.y as f64));
        let _ = window.set_size(LogicalSize::new(screen.width as f64, screen.height as f64));
    }
}

pub struct ZoneOverlay;

impl ZoneOverlay {
    pub fn new() -> Self {
        Self
    }

    pub fn show(
        &self,
        app_handle: &tauri::AppHandle,
        layout: &ZoneLayout,
        screen: ScreenDimensions,
    ) -> Result<(), String> {
        // Hide existing overlay if any
        self.hide()?;

        // Find screen index for window label. `screen` may be a work area (on Windows it
        // excludes the taskbar), so match the display that contains its center instead
        // of comparing bounds exactly.
        let screens = DisplayInfo::all().map_err(|e| format!("Failed to get screens: {}", e))?;
        let center_x = screen.x + screen.width / 2;
        let center_y = screen.y + screen.height / 2;
        let screen_idx = screens
            .iter()
            .position(|s| {
                center_x >= s.x
                    && center_x < s.x + s.width as i32
                    && center_y >= s.y
                    && center_y < s.y + s.height as i32
            })
            .unwrap_or(0);

        let window_label = format!("zone-overlay-{}", screen_idx);

        // Zone overlay opacity from settings (0.0–1.0), default 0.25
        let opacity = SettingsStore::new(app_handle)
            .ok()
            .and_then(|s| s.get_zone_overlay_opacity().ok())
            .unwrap_or(0.25);

        // Prepare overlay data for URL params and events
        let overlay_data = serde_json::json!({
            "layout": layout,
            "screen": {
                "x": screen.x,
                "y": screen.y,
                "width": screen.width,
                "height": screen.height,
            },
            "opacity": opacity,
        });

        let mut windows = OVERLAY_WINDOWS.lock().unwrap();

        // Check if window already exists, if not create it
        let is_new_window = !windows.contains_key(&window_label);
        
        if is_new_window {
            // Create new window (hidden initially) with data in URL params
            // Encode layout and screen data as base64 JSON for URL parameter
            let data_json = serde_json::to_string(&overlay_data)
                .map_err(|e| format!("Failed to serialize overlay data: {}", e))?;
            let data_b64 = URL_SAFE.encode(data_json.as_bytes());
            
            // Create URL with encoded data
            let url = format!("index.html?data={}#/zone-overlay", data_b64);
            
            let mut window_builder = WebviewWindowBuilder::new(
                app_handle,
                &window_label,
                WebviewUrl::App(url.into()),
            )
            .title("Zone Overlay")
            .inner_size(screen.width as f64, screen.height as f64)
            .position(screen.x as f64, screen.y as f64)
            .visible(false) // Create hidden
            .resizable(false)
            .decorations(false)
            .skip_taskbar(true)
            .closable(false)
            .focused(false)
            .always_on_top(true); // Keep overlay on top

            if app_handle.config().app.macos_private_api || cfg!(target_os = "windows") {
                window_builder = window_builder.transparent(true);
            }

            let window = window_builder.build()
                .map_err(|e| format!("Failed to create overlay window: {}", e))?;
            
            windows.insert(window_label.clone(), window);
        }

        // Get the window (either existing or newly created)
        if let Some(window) = windows.get(&window_label) {
            // An existing window may have been created for different bounds (another
            // work area, a changed resolution or taskbar), so place it every time
            place_window(window, screen);

            // Send overlay data via event (works for both new and existing windows)
            // For new windows: URL params provide initial data, event provides updates/redundancy
            // For existing windows: event provides the data
            let _ = window.emit_to(window.label(), "overlay-data", &overlay_data);
            
            // Show the window
            let _ = window.show();
        }

        Ok(())
    }

    pub fn hide(&self) -> Result<(), String> {
        let windows = OVERLAY_WINDOWS.lock().unwrap();

        for (_label, window) in windows.iter() {
            // Hide instead of destroy
            let _ = window.hide();
        }

        Ok(())
    }

    pub fn update_mouse_position(
        &self,
        x: i32,
        y: i32,
    ) -> Result<(), String> {
        let windows = OVERLAY_WINDOWS.lock().unwrap();

        for (_label, window) in windows.iter() {
            // Emit virtual cursor position event for hover effects
            // The webview can't receive real mouse events because the window is above it,
            // so we emit the cursor position as a virtual cursor event
            let _ = window.emit_to(window.label(), "virtual-cursor", serde_json::json!({ "x": x, "y": y }));
        }

        Ok(())
    }
}
