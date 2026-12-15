//! Feature-gated (`gpu-terminal`) Tauri plugin exposing the frozen Wave 1 native GPU terminal IPC
//! commands and bridging AppKit surface events back to the invoking webview.
//!
//! Concept map:
//! - `contract`: frozen IPC wire types returned by the commands.
//! - `events`: frozen `gpu-terminal:*` webview event names and payload shapes.
//! - `state`: managed Tauri state, per-terminal surface records and the pluggable backend.
//! - `input`: AppKit surface input dispatch into webview events.
//! - `commands`: the frozen Tauri 2 IPC commands.
//! - `tests`: IPC roundtrip proofs against the mock runtime.

pub mod commands;
pub mod contract;
pub mod events;
pub mod input;
pub mod state;

#[cfg(test)]
mod tests;

use tauri::ipc::CapabilityBuilder;
use tauri::plugin::TauriPlugin;
use tauri::{Manager, Runtime};

const PLUGIN_NAME: &str = "gpu-terminal";

const PLUGIN_PERMISSIONS: [&str; 15] = [
    "gpu-terminal:allow-gpu-terminal-attach",
    "gpu-terminal:allow-gpu-terminal-set-rect",
    "gpu-terminal:allow-gpu-terminal-detach",
    "gpu-terminal:allow-gpu-terminal-write",
    "gpu-terminal:allow-gpu-terminal-resize",
    "gpu-terminal:allow-gpu-terminal-set-theme",
    "gpu-terminal:allow-gpu-terminal-set-font",
    "gpu-terminal:allow-gpu-terminal-focus",
    "gpu-terminal:allow-gpu-terminal-scroll",
    "gpu-terminal:allow-gpu-terminal-scroll-to-bottom",
    "gpu-terminal:allow-gpu-terminal-find",
    "gpu-terminal:allow-gpu-terminal-selection",
    "gpu-terminal:allow-gpu-terminal-serialize",
    "gpu-terminal:allow-gpu-terminal-turns",
    "gpu-terminal:allow-gpu-terminal-play-lines",
];

/// Build the `gpu-terminal` Tauri plugin with all 15 frozen IPC commands and runtime capability
/// grants (scoped to feature `gpu-terminal` so default builds stay unchanged).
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
            commands::gpu_terminal_scroll,
            commands::gpu_terminal_scroll_to_bottom,
            commands::gpu_terminal_find,
            commands::gpu_terminal_selection,
            commands::gpu_terminal_serialize,
            commands::gpu_terminal_turns,
            commands::gpu_terminal_play_lines,
        ])
        .build()
}
