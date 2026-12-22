//! Native integration owns Objective-C objects and thread obligations; callers supply only safe handles.
#[cfg(all(feature = "app", target_vendor = "apple"))]
mod error;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use error::Error;
#[cfg(all(feature = "app", target_vendor = "apple"))]
mod webkit_rate;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use webkit_rate::{Missing, Preferences, plugin};
#[cfg(all(feature = "app", target_vendor = "apple"))]
mod application;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use application::{set_application_icon, watch, watch_fullscreen};

#[cfg(all(feature = "app", target_vendor = "apple"))]
mod capture;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use capture::{CapturePanel, CapturePanelState, register_capture};

// WKPreferences requires the process main thread, so these actual-WebKit proofs use a main-thread harness.
#[cfg(test)]
fn main() {
    #[cfg(all(feature = "app", target_vendor = "apple"))]
    webkit_rate::tests::run();
    #[cfg(feature = "gpu-terminal")]
    gpu_surface::tests::run();
}

#[cfg(feature = "gpu-terminal")]
pub mod gpu_surface;
#[cfg(feature = "gpu-terminal")]
pub use gpu_surface::{
    Chord, Chords, Composition, CursorCell, Focus, Grid, KeyRoute, Layout, Responder, SurfaceEvent,
    command_bytes, cursor_rect, route_key,
};
#[cfg(all(feature = "gpu-terminal", target_os = "macos"))]
mod gpu_surface_view;
#[cfg(all(feature = "gpu-terminal", target_os = "macos"))]
pub use gpu_surface_view::{attach, detach, pointer_down, set_cursor, set_hidden, set_layout};

#[cfg(all(feature = "app", target_vendor = "apple"))]
mod transparency;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use transparency::watch_transparency;

/// External error messages may carry window titles, paths or user text.
#[cfg(all(feature = "app", target_vendor = "apple"))]
fn diagnostic(operation: &'static str, error: &tauri::Error) {
    let cause = match error {
        tauri::Error::Json(_) => "event serialization failed",
        tauri::Error::Runtime(_) => "native runtime failed",
        tauri::Error::WindowNotFound => "window not found",
        tauri::Error::WebviewNotFound => "webview not found",
        _ => "native dispatch failed",
    };
    log::warn!(target: "roundup::shell", "{operation}: {cause}");
}

#[cfg(all(feature = "app", target_vendor = "apple"))]
mod menu;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use menu::{context_menu, project_menu_hints};

#[cfg(all(feature = "app", target_vendor = "apple"))]
mod notification;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use notification::{banner_denied, banner_permission};

#[cfg(all(feature = "app", target_vendor = "apple"))]
mod alert;
#[cfg(all(feature = "app", target_vendor = "apple"))]
pub use alert::{question_alert, removal_alert};

#[cfg(all(feature = "app", target_os = "macos"))]
mod webview_data;
#[cfg(all(feature = "app", target_os = "macos"))]
pub use webview_data::webview_data_path;

#[cfg(all(feature = "app", target_os = "macos"))]
mod dock;
#[cfg(all(feature = "app", target_os = "macos"))]
pub use dock::{DockMenu, Row};

#[cfg(all(feature = "app", target_os = "macos"))]
mod rows;
#[cfg(all(feature = "app", target_os = "macos"))]
pub use rows::{TrayRow, apply as apply_rows, set_tray_menu, style_tray, watch_menu_tracking};

mod look;
pub use look::{Look, Tone};

#[cfg(target_vendor = "apple")]
mod background;
#[cfg(target_vendor = "apple")]
pub use background::run_in_background;

#[cfg(target_vendor = "apple")]
mod pressure;
#[cfg(target_vendor = "apple")]
pub use pressure::Pressure;
