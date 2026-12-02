//! Platform event hints are optional; visual sampling and speech gates are shared.
#[cfg(target_os = "windows")]
#[path = "capture_events_windows.rs"]
mod backend;
#[cfg(target_os = "windows")]
pub use backend::*;
#[cfg(target_os = "macos")]
pub fn active(_value: bool) {}
#[cfg(target_os = "macos")]
pub fn target(_mode: crate::capture_settings::CaptureMode) {}
#[cfg(target_os = "macos")]
pub fn watch(_tx: std::sync::mpsc::Sender<crate::Message>, _ctx: eframe::egui::Context) {
    // AX notifications are explicitly deferred; pixels are still checked while speaking.
}
