use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use native::gpu_surface::{
    CursorRect, SurfaceRect as NativeRect, recreate_webview_wgpu_surface,
    set_webview_surface_cursor, set_webview_surface_rect,
};
use tauri::{Emitter, Runtime, WebviewWindow};
use tokio::time::{Instant, MissedTickBehavior, interval_at};

use crate::{Unpoisoned, diagnostics};

use gpu_terminal_engine::{
    Drawing, EngineError, FrameStats, GpuTerminal, GpuTerminalManager, RenderError, Surroundings,
    TerminalEngineEvent,
};

use super::events::{EVENT_LOST, LostEventPayload, emit_engine_events};
use super::input::emit_and_draw;
use super::state::{
    SessionSnapshot, capture_snapshot_for_events, engine_failure, is_wry_runtime, to_engine_rect,
};

const DRAG_SCROLL_ROW: Duration = Duration::from_millis(15);

#[derive(Clone, Copy, Debug, Default)]
struct RenderSlot {
    in_flight: bool,
    dirty: bool,
}

#[derive(Default)]
pub(super) struct RenderCoalescer {
    slots: Mutex<HashMap<String, RenderSlot>>,
    hidden: Mutex<HashSet<String>>,
    resetting: Mutex<HashSet<String>>,
    cursors: Mutex<HashMap<String, CursorRect>>,
    due_redraws: Mutex<HashSet<String>>,
    window_inactive: AtomicBool,
    reduce_motion: AtomicBool,
    drag_scrolls: Mutex<HashSet<String>>,
    writes: AtomicU64,
}

impl RenderCoalescer {
    pub(super) fn count_write(&self) -> u64 {
        self.writes.fetch_add(1, Ordering::SeqCst).saturating_add(1)
    }

    pub(super) fn set_visible(&self, terminal_id: &str, visible: bool) {
        let mut hidden = self.hidden.lock().unpoisoned();
        if visible {
            hidden.remove(terminal_id);
        } else {
            hidden.insert(terminal_id.to_owned());
        }
    }

    pub(super) fn is_hidden(&self, terminal_id: &str) -> bool {
        self.hidden.lock().unpoisoned().contains(terminal_id)
    }

    pub(super) fn await_snapshot(&self, terminal_id: &str) {
        self.resetting
            .lock()
            .unpoisoned()
            .insert(terminal_id.to_owned());
    }

    pub(super) fn snapshot_written(&self, terminal_id: &str) {
        self.resetting.lock().unpoisoned().remove(terminal_id);
    }

    pub(super) fn writes(&self) -> u64 {
        self.writes.load(Ordering::SeqCst)
    }

    pub(super) fn draws(&self, terminal_id: &str) -> bool {
        !self.is_hidden(terminal_id) && !self.resetting.lock().unpoisoned().contains(terminal_id)
    }

    pub(super) fn set_window_active(&self, active: bool) {
        self.window_inactive.store(!active, Ordering::Relaxed);
    }

    pub(super) fn set_reduce_motion(&self, reduce: bool) {
        self.reduce_motion.store(reduce, Ordering::Relaxed);
    }

    fn surroundings(&self) -> Surroundings {
        Surroundings {
            window_active: !self.window_inactive.load(Ordering::Relaxed),
            reduce_motion: self.reduce_motion.load(Ordering::Relaxed),
        }
    }

    pub(super) fn cursor_changed(&self, terminal_id: &str, next: CursorRect) -> bool {
        let mut cursors = self.cursors.lock().unpoisoned();
        if cursors.get(terminal_id) == Some(&next) {
            return false;
        }
        cursors.insert(terminal_id.to_owned(), next);
        true
    }

    pub(super) fn drop_slot(&self, terminal_id: &str) {
        self.slots.lock().unpoisoned().remove(terminal_id);
        self.hidden.lock().unpoisoned().remove(terminal_id);
        self.resetting.lock().unpoisoned().remove(terminal_id);
        self.cursors.lock().unpoisoned().remove(terminal_id);
        self.due_redraws.lock().unpoisoned().remove(terminal_id);
        self.drag_scrolls.lock().unpoisoned().remove(terminal_id);
    }
}

fn render_one_frame<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &GpuTerminalManager,
    renders: &RenderCoalescer,
    terminal_id: &str,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    if !renders.draws(terminal_id) {
        let (events, snapshot) = {
            let mut session = handle.session();
            let events = session.drain_events();
            let snapshot = capture_snapshot_for_events(&session, &events);
            (events, snapshot)
        };
        emit_engine_events(window, terminal_id, events, &snapshot);
        return;
    }
    handle.session().set_surroundings(renders.surroundings());
    let writes = renders.writes();
    let rendered = loop {
        let rendered = draw(&handle);
        if !matches!(rendered, Err(EngineError::Render(RenderError::Lost))) {
            break rendered;
        }
        if !(handle.session().claim_rebuild() && rebuild(window, &handle, terminal_id)) {
            give_up(window, renders, terminal_id);
            return;
        }
    };
    let rendered = rendered.map(|(_stats, events)| {
        let snapshot = SessionSnapshot {
            drawn_writes: Some(writes),
            ..capture_snapshot_for_events(&handle.session(), &events)
        };
        (events, snapshot)
    });
    match rendered {
        Ok((events, snapshot)) => {
            if is_wry_runtime::<R>() && renders.cursor_changed(terminal_id, snapshot.cursor_rect) {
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

fn draw(handle: &GpuTerminal) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
    on_layer(handle, |drawing| drawing.render_frame())
}

/// Draws or resizes under one lock and commits the layer's changes before letting it go. A worker
/// thread has no run loop to commit them later, so they would keep the layer and its drawables.
pub(super) fn on_layer<T>(handle: &GpuTerminal, change: impl FnOnce(&mut Drawing<'_>) -> T) -> T {
    let mut drawing = handle.drawing();
    #[cfg(target_os = "macos")]
    return native::gpu_surface::GpuSurfaceHost::with_layer_transaction(|| change(&mut drawing));
    #[cfg(not(target_os = "macos"))]
    change(&mut drawing)
}

fn rebuild<R: Runtime>(window: &WebviewWindow<R>, handle: &GpuTerminal, terminal_id: &str) -> bool {
    let rebuilt = if is_wry_runtime::<R>() {
        match recreate_webview_wgpu_surface(window, terminal_id.to_owned()) {
            Ok((metrics, instance, surface)) => on_layer(handle, |drawing| {
                drawing.attach_raw_surface(
                    instance,
                    surface,
                    to_engine_rect(metrics.frame),
                    metrics.scale,
                )
            }),
            Err(error) => {
                diagnostics::report("recreate gpu-terminal surface", &error.to_string());
                return false;
            }
        }
    } else {
        handle.drawing().rebuild_headless()
    };
    rebuilt
        .inspect_err(|error| engine_failure("rebuild gpu-terminal renderer", error))
        .is_ok()
}

fn give_up<R: Runtime>(window: &WebviewWindow<R>, renders: &RenderCoalescer, terminal_id: &str) {
    renders.set_visible(terminal_id, false);
    if is_wry_runtime::<R>() {
        let none = NativeRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        if let Err(error) =
            set_webview_surface_rect(window, terminal_id.to_owned(), none, 1.0, false)
        {
            diagnostics::report("hide lost gpu-terminal surface", &error.to_string());
        }
    }
    let lost = LostEventPayload {
        terminal_id: terminal_id.to_owned(),
    };
    if let Err(error) = window.emit(EVENT_LOST, lost) {
        diagnostics::failure("emit gpu-terminal lost", &error);
    }
}

fn redraw_when_due<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
) {
    if !renders.draws(terminal_id) {
        return;
    }
    let Some(left) = manager
        .get(terminal_id)
        .and_then(|handle| handle.session().redraw_in())
    else {
        return;
    };
    if !renders
        .due_redraws
        .lock()
        .unpoisoned()
        .insert(terminal_id.to_owned())
    {
        return;
    }
    let window = window.clone();
    let manager = Arc::clone(manager);
    let renders = Arc::clone(renders);
    let id = terminal_id.to_owned();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(left).await;
        renders.due_redraws.lock().unpoisoned().remove(&id);
        schedule_render(&window, &manager, &renders, &id);
    });
}

pub(super) fn redraw_all<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
) {
    for terminal_id in manager.ids() {
        schedule_render(window, manager, renders, &terminal_id);
    }
}

pub(super) fn keep_cursor_lit<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
) {
    let was_dark = manager
        .get(terminal_id)
        .is_some_and(|handle| handle.session().keep_cursor_lit());
    if was_dark {
        schedule_render(window, manager, renders, terminal_id);
    }
}

pub(super) fn scroll_while_dragged_past_edge<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
) {
    let past_edge = |id: &str| {
        manager
            .get(id)
            .is_some_and(|handle| handle.session().drags_past_edge())
    };
    if !past_edge(terminal_id)
        || !renders
            .drag_scrolls
            .lock()
            .unpoisoned()
            .insert(terminal_id.to_owned())
    {
        return;
    }
    let window = window.clone();
    let manager = Arc::clone(manager);
    let renders = Arc::clone(renders);
    let id = terminal_id.to_owned();
    tauri::async_runtime::spawn(async move {
        let mut every_row = interval_at(Instant::now() + DRAG_SCROLL_ROW, DRAG_SCROLL_ROW);
        every_row.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            every_row.tick().await;
            let scrolled = manager
                .get(&id)
                .and_then(|handle| handle.session().scroll_past_edge());
            let Some(events) = scrolled else {
                break;
            };
            emit_and_draw(&window, &manager, &renders, &id, events);
        }
        renders.drag_scrolls.lock().unpoisoned().remove(&id);
    });
}

pub(super) fn schedule_render<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
) {
    if !is_wry_runtime::<R>() {
        render_one_frame(window, manager, renders, terminal_id);
        redraw_when_due(window, manager, renders, terminal_id);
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
            render_one_frame(&win, &mgr, &coalescer, &id);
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
        redraw_when_due(&win, &mgr, &coalescer, &id);
    });
}
