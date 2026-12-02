//! OS-selected services; the review state and renderers remain shared.
#[cfg(target_os = "windows")]
#[path = "platform_windows.rs"]
mod backend;
#[cfg(target_os = "macos")]
#[path = "platform_macos.rs"]
mod backend;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
compile_error!("Pulse currently supports Windows and the macOS prototype only.");
pub use backend::*;
