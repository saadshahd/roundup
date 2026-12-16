//! Feature-gated (`gpu-terminal`) Tauri plugin bridging macOS AppKit `NSView` + `CAMetalLayer`
//! surfaces (`native::gpu_surface`) to the native `gpu-terminal-engine` (`libghostty-vt` + `wgpu`
//! Metal renderer + `gpu-terminal-host` protocol parity) and emitting aligned `gpu-terminal:*`
//! events back to `apps/desktop/src/terminal/nativeEmulator.ts`.
//!
//! Concept map:
//! - `events`: frozen `gpu-terminal:*` event names, payload shapes, and emission.
//! - `state`: managed engine sessions, snapshots, boundary type conversion, error mapping.
//! - `render`: frame-coalesced Metal GPU render scheduling.
//! - `input`: AppKit surface input translation into engine key/mouse/scroll/IME events.
//! - `commands`: the 21 frozen Tauri 2 IPC commands.
//! - `tests`: end-to-end IPC roundtrip proof against the mock runtime.

pub mod commands;
pub mod events;
pub mod input;
pub mod render;
pub mod state;

#[cfg(test)]
mod tests;

use tauri::ipc::CapabilityBuilder;
use tauri::plugin::TauriPlugin;
use tauri::{Manager, Runtime};

const PLUGIN_NAME: &str = "gpu-terminal";

const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;

const PLUGIN_PERMISSIONS: [&str; 21] = [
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
    "gpu-terminal:allow-gpu-terminal-select-turn",
    "gpu-terminal:allow-gpu-terminal-play-lines",
    "gpu-terminal:allow-gpu-terminal-reset",
    "gpu-terminal:allow-gpu-terminal-set-pictures",
    "gpu-terminal:allow-gpu-terminal-paste",
    "gpu-terminal:allow-gpu-terminal-scroll-place",
    "gpu-terminal:allow-gpu-terminal-restore-scroll",
];

/// Build the `gpu-terminal` Tauri plugin with all 21 native GPU terminal IPC commands and runtime
/// capability grants (scoped to feature `gpu-terminal` so default builds stay unchanged).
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
        .build()
}
