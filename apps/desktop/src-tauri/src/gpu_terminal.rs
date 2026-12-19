pub mod commands;
pub mod events;
pub mod input;
pub mod render;
pub mod state;

#[cfg(test)]
mod gt3_visibility_tests;
#[cfg(test)]
mod tests;

use tauri::ipc::CapabilityBuilder;
use tauri::plugin::TauriPlugin;
use tauri::{Manager, Runtime, WebviewWindow, WindowEvent};

const PLUGIN_NAME: &str = "gpu-terminal";

const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;

const PLUGIN_PERMISSIONS: [&str; 22] = [
    "gpu-terminal:allow-gpu-terminal-attach",
    "gpu-terminal:allow-gpu-terminal-set-rect",
    "gpu-terminal:allow-gpu-terminal-detach",
    "gpu-terminal:allow-gpu-terminal-write",
    "gpu-terminal:allow-gpu-terminal-resize",
    "gpu-terminal:allow-gpu-terminal-set-theme",
    "gpu-terminal:allow-gpu-terminal-set-font",
    "gpu-terminal:allow-gpu-terminal-focus",
    "gpu-terminal:allow-gpu-terminal-mouse",
    "gpu-terminal:allow-gpu-terminal-scroll",
    "gpu-terminal:allow-gpu-terminal-scroll-to-bottom",
    "gpu-terminal:allow-gpu-terminal-find",
    "gpu-terminal:allow-gpu-terminal-selection",
    "gpu-terminal:allow-gpu-terminal-serialize",
    "gpu-terminal:allow-gpu-terminal-turns",
    "gpu-terminal:allow-gpu-terminal-select-turn",
    "gpu-terminal:allow-gpu-terminal-play-lines",
    "gpu-terminal:allow-gpu-terminal-reset",
    "gpu-terminal:allow-gpu-terminal-set-pictures",
    "gpu-terminal:allow-gpu-terminal-paste",
    "gpu-terminal:allow-gpu-terminal-scroll-place",
    "gpu-terminal:allow-gpu-terminal-restore-scroll",
];

fn resync_surfaces<R: Runtime>(window: &WebviewWindow<R>) {
    if native::gpu_surface::resync_webview_surfaces(window).is_err() {
        log::warn!(target: "roundup::shell", "resync gpu terminal surfaces: native resync failed");
    }
}

fn on_window_event<R: Runtime>(
    app: &tauri::AppHandle<R>,
    label: &str,
    event: &WindowEvent,
    resync: impl Fn(&WebviewWindow<R>),
) {
    if label != "main"
        || !matches!(
            event,
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }
        )
    {
        return;
    }
    if let Some(window) = app.get_webview_window(label) {
        resync(&window);
    }
}

pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new(PLUGIN_NAME)
        .setup(|app, _| {
            app.manage(state::GpuTerminalState::default());
            let mut capability = CapabilityBuilder::new(PLUGIN_NAME).window("*");
            for permission in PLUGIN_PERMISSIONS {
                capability = capability.permission(permission);
            }
            app.add_capability(capability)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::gpu_terminal_attach,
            commands::gpu_terminal_set_rect,
            commands::gpu_terminal_detach,
            commands::gpu_terminal_write,
            commands::gpu_terminal_resize,
            commands::gpu_terminal_set_theme,
            commands::gpu_terminal_set_font,
            commands::gpu_terminal_focus,
            commands::gpu_terminal_mouse,
            commands::gpu_terminal_scroll,
            commands::gpu_terminal_scroll_to_bottom,
            commands::gpu_terminal_find,
            commands::gpu_terminal_selection,
            commands::gpu_terminal_serialize,
            commands::gpu_terminal_turns,
            commands::gpu_terminal_select_turn,
            commands::gpu_terminal_play_lines,
            commands::gpu_terminal_reset,
            commands::gpu_terminal_set_pictures,
            commands::gpu_terminal_paste,
            commands::gpu_terminal_scroll_place,
            commands::gpu_terminal_restore_scroll,
        ])
        .on_event(|app, event| {
            if let tauri::RunEvent::WindowEvent { label, event, .. } = event {
                on_window_event(app, label, event, resync_surfaces);
            }
        })
        .build()
}
