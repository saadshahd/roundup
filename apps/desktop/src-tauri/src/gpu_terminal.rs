#[macro_use]
mod command_list;
pub mod commands;
pub mod events;
pub mod input;
pub mod native_events;
pub mod render;
pub mod state;

#[cfg(test)]
mod fp11555e_tests;
#[cfg(test)]
mod gn1_native_event_tests;
#[cfg(test)]
mod gt10_frame_clock_tests;
#[cfg(test)]
mod gt19_scroll_tests;
#[cfg(test)]
mod gt24_reset_tests;
#[cfg(test)]
mod gt34_hold_tests;
#[cfg(test)]
mod gt36_blink_tests;
#[cfg(test)]
mod gt3_visibility_tests;
#[cfg(test)]
mod gt45_selection_tests;
#[cfg(test)]
mod gt50_close_tests;
#[cfg(test)]
mod gt51_loss_tests;
#[cfg(test)]
mod gt52_clipboard_tests;
#[cfg(test)]
mod gt54_cursor_keys_tests;
#[cfg(test)]
mod gt60_compact_tests;
#[cfg(test)]
mod gt7_link_tests;
#[cfg(test)]
mod gtc1_command_list_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod u418_paste_image_tests;

use tauri::ipc::CapabilityBuilder;
use tauri::plugin::TauriPlugin;
use tauri::{Manager, RunEvent, Runtime, WebviewWindow, WindowEvent};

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
        gpu_state.lanes().post(
            window,
            &terminal_id,
            native_events::NativeEvent::WindowResync {
                metrics,
                reconfigure_engine,
            },
        );
    }
}

fn apply_window_resync<R: Runtime>(
    window: &WebviewWindow<R>,
    gpu_state: &state::GpuTerminalState,
    terminal_id: &str,
    metrics: native::gpu_surface::SurfaceMetrics,
    reconfigure_engine: bool,
) {
    let Some(handle) = gpu_state.manager().get(terminal_id) else {
        return;
    };
    let needs_engine = reconfigure_engine || {
        let session = handle.session();
        (f64::from(session.cell_metrics().dpr) - metrics.scale).abs() >= f64::EPSILON
    };
    if !needs_engine {
        return;
    }
    let resized = {
        let mut drawing = handle.drawing();
        let resized = drawing.set_rect(state::to_engine_rect(metrics.frame), metrics.scale, true);
        drawing.reconfigure();
        resized
    };
    let resynced = match resized {
        Ok(_) => {
            let mut session = handle.session();
            Some((session.drain_events(), state::capture_snapshot(&session)))
        }
        Err(error) => {
            state::engine_failure("resync gpu-terminal window surface", &error);
            None
        }
    };
    if let Some((events, snapshot)) = resynced {
        events::emit_engine_events(window, terminal_id, events, &snapshot);
        render::schedule_render(
            window,
            gpu_state.manager(),
            gpu_state.renders(),
            terminal_id,
        );
    }
}

pub(super) fn handle_window_event<R, F>(
    app: &tauri::AppHandle<R>,
    label: &str,
    event: &WindowEvent,
    resync_host: F,
) where
    R: Runtime,
    F: FnOnce(
        &WebviewWindow<R>,
        Option<f64>,
    ) -> Result<
        Vec<(String, native::gpu_surface::SurfaceMetrics)>,
        native::gpu_surface::SurfaceError,
    >,
{
    if let WindowEvent::Focused(active) = event
        && let Some(window) = app.get_webview_window(label)
    {
        let gpu_state = window.state::<state::GpuTerminalState>();
        gpu_state.renders().set_window_active(*active);
        render::redraw_all(&window, gpu_state.manager(), gpu_state.renders());
    }
    let (scale_override, reconfigure_engine) = match event {
        WindowEvent::Focused(true) => (None, true),
        WindowEvent::Resized(_) => (None, false),
        WindowEvent::ScaleFactorChanged { scale_factor, .. } => (Some(*scale_factor), true),
        _ => return,
    };
    let Some(window) = app.get_webview_window(label) else {
        return;
    };
    let Ok(surfaces) = resync_host(&window, scale_override) else {
        return;
    };
    if surfaces.is_empty() {
        return;
    }
    let gpu_state = window.state::<state::GpuTerminalState>();
    apply_window_resync_metrics(&window, &gpu_state, surfaces, reconfigure_engine);
}

macro_rules! generate_handler {
    ($($name:ident,)*) => {
        tauri::generate_handler![$(commands::$name),*]
    };
}

fn handler<R: Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    gpu_terminal_commands!(generate_handler)
}

pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new(PLUGIN_NAME)
        .setup(|app, _| {
            app.manage(state::GpuTerminalState::new(state::app_clipboard(app)));
            #[cfg(target_vendor = "apple")]
            {
                let app = app.clone();
                native::watch_reduce_motion(move |reduce| {
                    let gpu_state = app.state::<state::GpuTerminalState>();
                    gpu_state.renders().set_reduce_motion(reduce);
                    for window in app.webview_windows().values() {
                        render::redraw_all(window, gpu_state.manager(), gpu_state.renders());
                    }
                });
            }
            let mut capability = CapabilityBuilder::new(PLUGIN_NAME).window("*");
            for command in command_list::COMMANDS {
                let permission = format!("{PLUGIN_NAME}:allow-{}", command.replace('_', "-"));
                capability = capability.permission(permission);
            }
            app.add_capability(capability)?;
            Ok(())
        })
        .on_event(|app, event| {
            if let RunEvent::WindowEvent { label, event, .. } = event {
                handle_window_event(app, label, event, |window, scale_override| {
                    if !state::is_wry_runtime::<R>() {
                        return Ok(Vec::new());
                    }
                    native::gpu_surface::resync_webview_window_surfaces(window, scale_override)
                });
            }
        })
        .invoke_handler(handler())
        .build()
}
