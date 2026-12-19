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
use tauri::{Manager, RunEvent, Runtime, WebviewWindow, WindowEvent};

use crate::Unpoisoned;

const PLUGIN_NAME: &str = "gpu-terminal";

const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;

pub(super) fn apply_window_resync_metrics<R: Runtime>(
    window: &WebviewWindow<R>,
    gpu_state: &state::GpuTerminalState,
    surfaces: Vec<(String, native::gpu_surface::SurfaceMetrics)>,
    reconfigure_engine: bool,
) {
    for (terminal_id, metrics) in surfaces {
        if !metrics.visible || gpu_state.renders().is_hidden(&terminal_id) {
            continue;
        }
        let Some(handle) = gpu_state.manager().get(&terminal_id) else {
            continue;
        };
        let needs_engine = reconfigure_engine || {
            let session = handle.lock().unpoisoned();
            (f64::from(session.cell_metrics().dpr) - metrics.scale).abs() >= f64::EPSILON
        };
        if !needs_engine {
            continue;
        }
        let resynced = {
            let mut session = handle.lock().unpoisoned();
            match session.set_rect(state::to_engine_rect(metrics.frame), metrics.scale, true) {
                Ok(_) => Some((session.drain_events(), state::capture_snapshot(&session))),
                Err(error) => {
                    state::engine_failure("resync gpu-terminal window surface", &error);
                    None
                }
            }
        };
        if let Some((events, snapshot)) = resynced {
            events::emit_engine_events(window, &terminal_id, events, &snapshot);
            render::schedule_render(
                window,
                gpu_state.manager(),
                gpu_state.renders(),
                &terminal_id,
            );
        }
    }
}

pub(super) fn classify_window_event(event: &WindowEvent) -> Option<(Option<f64>, bool)> {
    match event {
        WindowEvent::Focused(true) => Some((None, true)),
        WindowEvent::Resized(_) => Some((None, false)),
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => Some((Some(*scale_factor), true)),
        _ => None,
    }
}

fn resync_window_surfaces<R: Runtime>(
    window: &WebviewWindow<R>,
    scale_override: Option<f64>,
    reconfigure_engine: bool,
) {
    if !state::is_wry_runtime::<R>() {
        return;
    }
    let Ok(surfaces) = native::gpu_surface::resync_webview_window_surfaces(window, scale_override)
    else {
        return;
    };
    if surfaces.is_empty() {
        return;
    }
    let gpu_state = window.state::<state::GpuTerminalState>();
    apply_window_resync_metrics(window, &gpu_state, surfaces, reconfigure_engine);
}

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
        .on_event(|app, event| {
            if let RunEvent::WindowEvent { label, event, .. } = event
                && let Some((scale_override, reconfigure_engine)) = classify_window_event(event)
                && let Some(window) = app.get_webview_window(label)
            {
                resync_window_surfaces(&window, scale_override, reconfigure_engine);
            }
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
