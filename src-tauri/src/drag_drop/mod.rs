// Linux has no input hook yet, so nothing starts a drag there
#![cfg_attr(target_os = "linux", allow(dead_code))]

pub mod move_detection;
pub mod overlay;
pub mod session;

#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "windows")]
pub use windows::start_drag_detection;

#[cfg(target_os = "macos")]
pub use macos::start_drag_detection;

#[cfg(target_os = "linux")]
pub use linux::start_drag_detection;
