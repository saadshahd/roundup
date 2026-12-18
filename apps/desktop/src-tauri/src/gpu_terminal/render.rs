use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use native::gpu_surface::set_webview_surface_cursor;
use tauri::{Runtime, WebviewWindow};

use crate::Unpoisoned;

use gpu_terminal_engine::GpuTerminalManager;

use super::events::emit_engine_events;
use super::state::{SessionSnapshot, capture_snapshot, engine_failure, is_wry_runtime};

#[derive(Clone, Copy, Debug, Default)]
struct RenderSlot {
    in_flight: bool,
    dirty: bool,
}

#[derive(Default)]
pub(super) struct RenderCoalescer {
    slots: Mutex<HashMap<String, RenderSlot>>,
}

impl RenderCoalescer {
    pub(super) fn drop_slot(&self, terminal_id: &str) {
        self.slots.lock().unpoisoned().remove(terminal_id);
    }
}

fn render_one_frame<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &GpuTerminalManager,
    terminal_id: &str,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    let rendered = {
        let mut session = handle.lock().unpoisoned();
        #[cfg(target_os = "macos")]
        let frame_res = native::gpu_surface::GpuSurfaceHost::with_layer_transaction(|| {
            session.render_frame_pipelined()
        });
        #[cfg(not(target_os = "macos"))]
        let frame_res = session.render_frame_pipelined();
        match frame_res {
            Ok((_stats, events)) => {
                let snapshot: SessionSnapshot = capture_snapshot(&session);
                Ok((events, snapshot))
            }
            Err(error) => Err(error),
        }
    };
    match rendered {
        Ok((events, snapshot)) => {
            if is_wry_runtime::<R>() {
                let _ = set_webview_surface_cursor(
                    window,
                    terminal_id.to_owned(),
                    snapshot.cursor_rect,
                );
            }
            emit_engine_events(window, terminal_id, events, &snapshot);
        }
        Err(error) => {
            engine_failure("render gpu-terminal frame", &error);
        }
    }
}

pub(super) fn schedule_render<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
) {
    if !is_wry_runtime::<R>() {
        render_one_frame(window, manager, terminal_id);
        return;
    }

    {
        let mut slots = renders.slots.lock().unpoisoned();
        let slot = slots.entry(terminal_id.to_owned()).or_default();
        if slot.in_flight {
            slot.dirty = true;
            return;
        }
        slot.in_flight = true;
        slot.dirty = false;
    }

    let win = window.clone();
    let mgr = Arc::clone(manager);
    let coalescer = Arc::clone(renders);
    let id = terminal_id.to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        loop {
            render_one_frame(&win, &mgr, &id);
            let mut slots = coalescer.slots.lock().unpoisoned();
            let keep_going = slots.get_mut(&id).is_some_and(|slot| {
                if slot.dirty {
                    slot.dirty = false;
                    true
                } else {
                    false
                }
            });
            if !keep_going {
                slots.remove(&id);
                break;
            }
        }
    });
}
