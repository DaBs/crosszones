use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;

use crate::{store::settings, window::PRIMARY_WINDOW_NAME};

pub fn create_window(app: &tauri::App) -> WebviewWindow {
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut window_builder =
        WebviewWindowBuilder::new(app, PRIMARY_WINDOW_NAME, WebviewUrl::default())
            .title("CrossZones")
            .visible(false)
            .inner_size(1300.0, 1120.0)
            .min_inner_size(1300.0, 1120.0);

    #[cfg(target_os = "macos")]
    {
        window_builder = window_builder.title_bar_style(TitleBarStyle::Overlay);
        window_builder = window_builder.title("");
    }

    let window = match window_builder.build() {
        Ok(window) => window,
        Err(e) => {
            log::error!("Failed to build window: {}", e);
            std::process::exit(1);
        }
    };

    if !settings::current(app.handle()).start_minimized {
        let _ = window.show();
    }

    window
}
