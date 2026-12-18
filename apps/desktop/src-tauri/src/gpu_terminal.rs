use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use gpu_terminal_engine::{
    FontConfig, GpuTerminalManager, GpuTerminalSession, MouseAction, PlayLineMatch, ScrollPlace,
    SerializedScreen, Size, SurfaceRect, TerminalEngineEvent, ThemePalette, TurnRow,
    default_theme_palette,
};
use rpc::{RpcError, code};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime, State, Webview};

use crate::Unpoisoned;
#[cfg(target_os = "macos")]
use crate::gpu_terminal_events::surface_payload;
use crate::gpu_terminal_events::{Snapshot, emit, payloads};
use crate::gpu_terminal_mouse::{MousePayload, Step, plan};
use crate::gpu_terminal_surface::Surfaces;

const DEFAULT_SIZE: Size = Size { cols: 80, rows: 24 };

#[derive(Default)]
struct Inner {
    manager: GpuTerminalManager,
    surfaces: Mutex<Surfaces>,
    dpr: Mutex<HashMap<String, f64>>,
}

#[derive(Clone, Default)]
struct GpuTerminal(Arc<Inner>);

fn internal(error: impl std::fmt::Display) -> RpcError {
    RpcError::new(code::INTERNAL, error.to_string())
}

fn session_error(error: gpu_terminal_engine::EngineError) -> RpcError {
    match error {
        gpu_terminal_engine::EngineError::NotFound(id) => {
            RpcError::new(code::NOT_FOUND, format!("terminal not found: {id}"))
        }
        other => internal(other),
    }
}

impl GpuTerminal {
    fn with<T>(
        &self,
        id: &str,
        run: impl FnOnce(&mut GpuTerminalSession) -> T,
    ) -> Result<T, RpcError> {
        self.0.manager.with_session(id, run).map_err(session_error)
    }

    fn webview_of(&self, id: &str) -> Option<String> {
        self.0
            .surfaces
            .lock()
            .unpoisoned()
            .webview_of(id)
            .map(str::to_owned)
    }

    fn dpr(&self, id: &str) -> f64 {
        self.0
            .dpr
            .lock()
            .unpoisoned()
            .get(id)
            .copied()
            .unwrap_or(1.0)
    }

    fn settle<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        id: &str,
        events: &[TerminalEngineEvent],
        session: &GpuTerminalSession,
    ) {
        let Some(label) = self.webview_of(id) else {
            return;
        };
        emit(app, &label, payloads(id, events, &|| Snapshot::of(session)));
        #[cfg(target_os = "macos")]
        mark_cursor(app, &label, session);
    }

    fn run<R: Runtime, T>(
        &self,
        app: &AppHandle<R>,
        id: &str,
        run: impl FnOnce(&mut GpuTerminalSession) -> (T, Vec<TerminalEngineEvent>),
    ) -> Result<T, RpcError> {
        self.with(id, |session| {
            let (value, events) = run(session);
            self.settle(app, id, &events, session);
            value
        })
    }
}

#[cfg(target_os = "macos")]
fn mark_cursor<R: Runtime>(app: &AppHandle<R>, label: &str, session: &GpuTerminalSession) {
    let Some(webview) = app.get_webview(label) else {
        return;
    };
    let (x, _, cell_width, cell_height) = session.cursor_rect_css();
    let row = session.view_rows().cursor.unwrap_or_default();
    let grid = native::Grid {
        cell_width,
        cell_height,
    };
    let col = (x / cell_width).max(0.0) as usize;
    if let Err(error) = native::set_cursor(&webview, grid, native::CursorCell { col, row }) {
        log::warn!(target: "roundup::shell", "gpu terminal cursor: {error}");
    }
}

#[cfg(target_os = "macos")]
fn attach_surface<R: Runtime>(state: &GpuTerminal, webview: &Webview<R>) -> Result<(), RpcError> {
    let sink_state = state.clone();
    let sink_webview = webview.clone();
    native::attach(webview, move |event| {
        let label = sink_webview.label();
        let Some(id) = sink_state
            .0
            .surfaces
            .lock()
            .unpoisoned()
            .active(label)
            .map(str::to_owned)
        else {
            return;
        };
        emit(
            sink_webview.app_handle(),
            label,
            vec![surface_payload(&id, &event)],
        );
    })
    .map_err(internal)
}

#[cfg(not(target_os = "macos"))]
fn attach_surface<R: Runtime>(_: &GpuTerminal, _: &Webview<R>) -> Result<(), RpcError> {
    Ok(())
}

#[cfg(target_os = "macos")]
fn place_surface<R: Runtime>(webview: &Webview<R>, rect: SurfaceRect, dpr: f64, visible: bool) {
    let result = native::set_layout(webview, rect, Vec::new(), dpr)
        .and_then(|()| native::set_hidden(webview, !visible));
    if let Err(error) = result {
        log::warn!(target: "roundup::shell", "gpu terminal layout: {error}");
    }
}

#[cfg(not(target_os = "macos"))]
fn place_surface<R: Runtime>(_: &Webview<R>, _: SurfaceRect, _: f64, _: bool) {}

#[cfg(target_os = "macos")]
fn detach_surface<R: Runtime>(webview: &Webview<R>) {
    if let Err(error) = native::detach(webview) {
        log::warn!(target: "roundup::shell", "gpu terminal detach: {error}");
    }
}

#[cfg(not(target_os = "macos"))]
fn detach_surface<R: Runtime>(_: &Webview<R>) {}

#[cfg(target_os = "macos")]
fn hand_pointer<R: Runtime>(webview: &Webview<R>, x: f64, y: f64) {
    if let Err(error) = native::pointer_down(webview, x, y) {
        log::warn!(target: "roundup::shell", "gpu terminal pointer: {error}");
    }
}

#[cfg(not(target_os = "macos"))]
fn hand_pointer<R: Runtime>(_: &Webview<R>, _: f64, _: f64) {}

#[tauri::command]
fn gpu_terminal_attach<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
) -> Result<(), RpcError> {
    if state.0.manager.get(&terminal_id).is_none() {
        state
            .0
            .manager
            .create_headless(
                &terminal_id,
                DEFAULT_SIZE,
                FontConfig::default(),
                default_theme_palette(),
            )
            .map_err(session_error)?;
    }
    state
        .with(&terminal_id, |session| session.set_rect(rect, dpr, true))?
        .map_err(session_error)?;
    state
        .0
        .dpr
        .lock()
        .unpoisoned()
        .insert(terminal_id.clone(), dpr);
    let first = state
        .0
        .surfaces
        .lock()
        .unpoisoned()
        .attach(webview.label(), &terminal_id);
    if first {
        attach_surface(&state, &webview)?;
    }
    state
        .0
        .surfaces
        .lock()
        .unpoisoned()
        .set_rect(&terminal_id, rect, true);
    place_surface(&webview, rect, dpr, true);
    Ok(())
}

#[tauri::command]
fn gpu_terminal_set_rect<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
) -> Result<Size, RpcError> {
    let size = state
        .with(&terminal_id, |session| session.set_rect(rect, dpr, visible))?
        .map_err(session_error)?;
    if dpr.is_finite() && dpr > 0.0 {
        state
            .0
            .dpr
            .lock()
            .unpoisoned()
            .insert(terminal_id.clone(), dpr);
    }
    let active = {
        let mut surfaces = state.0.surfaces.lock().unpoisoned();
        surfaces.set_rect(&terminal_id, rect, visible);
        surfaces.active(webview.label()) == Some(terminal_id.as_str())
    };
    if active {
        place_surface(&webview, rect, dpr, visible);
    }
    Ok(size)
}

#[tauri::command]
fn gpu_terminal_detach<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<(), RpcError> {
    let _ = state.with(&terminal_id, |session| session.detach_surface())?;
    state
        .0
        .manager
        .remove(&terminal_id)
        .map_err(session_error)?;
    state.0.dpr.lock().unpoisoned().remove(&terminal_id);
    let gone = state.0.surfaces.lock().unpoisoned().detach(&terminal_id);
    if gone.is_some_and(|(_, last)| last) {
        detach_surface(&webview);
    }
    Ok(())
}

#[tauri::command]
fn gpu_terminal_write<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    bytes: Vec<u8>,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| {
        session.write(&bytes);
        ((), session.drain_events())
    })
}

#[tauri::command]
fn gpu_terminal_resize<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), RpcError> {
    state
        .run(&app, &terminal_id, |session| {
            let resized = session.resize(Size { cols, rows });
            (resized, session.drain_events())
        })?
        .map_err(session_error)
}

#[tauri::command]
fn gpu_terminal_set_theme(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    theme: ThemePalette,
) -> Result<(), RpcError> {
    state.with(&terminal_id, |session| session.set_theme(theme))
}

#[tauri::command]
fn gpu_terminal_set_font(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    family: String,
    size: f32,
    line_height: f32,
) -> Result<(), RpcError> {
    state
        .with(&terminal_id, |session| {
            let mut font = session.font().clone();
            font.family = family;
            font.size_pt = size;
            font.line_height = line_height;
            session.set_font(font).map(|_| ())
        })?
        .map_err(session_error)
}

#[tauri::command]
fn gpu_terminal_focus<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    focused: bool,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| {
        session.set_focus(focused);
        ((), session.drain_events())
    })
}

#[tauri::command]
fn gpu_terminal_mouse<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, GpuTerminal>,
    mouse: MousePayload,
) -> Result<(), RpcError> {
    let id = mouse.terminal_id.clone();
    let dpr = state.dpr(&id);
    let app = webview.app_handle();
    let plan = state.with(&id, |session| {
        plan(
            &mouse,
            session.is_mouse_tracking(),
            session.view_rows().height,
            dpr,
        )
    })?;
    if let Some((x, y)) = plan.pointer {
        let responder = state.0.surfaces.lock().unpoisoned().pointer_down(&id, x, y);
        if responder.is_some() {
            let origin = state
                .0
                .surfaces
                .lock()
                .unpoisoned()
                .webview_of(&id)
                .is_some();
            if origin {
                hand_pointer(&webview, x, y);
            }
        }
    }
    state
        .run(app, &id, |session| {
            let mut events = Vec::new();
            let mut failure = None;
            for step in &plan.steps {
                let step_events = match *step {
                    Step::Begin { x, y, clicks } => Ok(session.begin_selection(x, y, clicks)),
                    Step::Extend { x, y } => Ok(session.extend_selection(x, y)),
                    Step::End => Ok(session.end_selection()),
                    Step::Forward {
                        action,
                        button,
                        x,
                        y,
                    } => {
                        let action: MouseAction = action;
                        session.handle_mouse_event(action, button, plan.mods, x, y)
                    }
                    Step::Scroll(lines) => Ok(session.scroll(lines)),
                };
                match step_events {
                    Ok(mut more) => events.append(&mut more),
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            (failure, events)
        })?
        .map_or(Ok(()), |error| Err(session_error(error)))
}

#[tauri::command]
fn gpu_terminal_scroll<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    delta_lines: i32,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| {
        ((), session.scroll(delta_lines))
    })
}

#[tauri::command]
fn gpu_terminal_scroll_to_bottom<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| {
        ((), session.scroll_to_bottom())
    })
}

#[tauri::command]
fn gpu_terminal_find<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    query: String,
    backwards: bool,
) -> Result<bool, RpcError> {
    state.run(&app, &terminal_id, |session| {
        let found = session.find(&query, backwards);
        (found, session.drain_events())
    })
}

#[tauri::command]
fn gpu_terminal_selection(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<String, RpcError> {
    state.with(&terminal_id, |session| session.selection())
}

#[tauri::command]
fn gpu_terminal_serialize(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<SerializedScreen, RpcError> {
    state.with(&terminal_id, |session| session.serialize())
}

#[tauri::command]
fn gpu_terminal_turns(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<Vec<TurnRow>, RpcError> {
    state.with(&terminal_id, |session| session.turns())
}

#[tauri::command]
fn gpu_terminal_select_turn<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    index: usize,
    extend: bool,
) -> Result<String, RpcError> {
    state.run(&app, &terminal_id, |session| {
        let selected = session
            .select_turn(index, extend)
            .map(|_| session.selection());
        let mut events = session.drain_events();
        events.push(TerminalEngineEvent::Frame);
        (selected.unwrap_or_default(), events)
    })
}

#[tauri::command]
fn gpu_terminal_play_lines(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    printed: Vec<String>,
) -> Result<Vec<PlayLineMatch>, RpcError> {
    state.with(&terminal_id, |session| {
        session.set_printed_commands(printed);
        session.play_lines()
    })
}

#[tauri::command]
fn gpu_terminal_reset<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| ((), session.reset()))
}

#[tauri::command]
fn gpu_terminal_set_pictures(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    pictures: Option<BTreeMap<String, String>>,
) -> Result<(), RpcError> {
    state.with(&terminal_id, |session| {
        session.set_pictures(pictures.as_ref())
    })
}

#[tauri::command]
fn gpu_terminal_paste<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    text: String,
) -> Result<(), RpcError> {
    state
        .run(&app, &terminal_id, |session| match session.paste(&text) {
            Ok(events) => (Ok(()), events),
            Err(error) => (Err(error), Vec::new()),
        })?
        .map_err(session_error)
}

#[tauri::command]
fn gpu_terminal_scroll_place(
    state: State<'_, GpuTerminal>,
    terminal_id: String,
) -> Result<Option<ScrollPlace>, RpcError> {
    state.with(&terminal_id, |session| session.scroll_place())
}

#[tauri::command]
fn gpu_terminal_restore_scroll<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, GpuTerminal>,
    terminal_id: String,
    place: ScrollPlace,
) -> Result<(), RpcError> {
    state.run(&app, &terminal_id, |session| {
        ((), session.restore_scroll(&place))
    })
}

pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("gpu-terminal")
        .setup(|app, _| {
            app.manage(GpuTerminal::default());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            gpu_terminal_attach,
            gpu_terminal_set_rect,
            gpu_terminal_detach,
            gpu_terminal_write,
            gpu_terminal_resize,
            gpu_terminal_set_theme,
            gpu_terminal_set_font,
            gpu_terminal_focus,
            gpu_terminal_mouse,
            gpu_terminal_scroll,
            gpu_terminal_scroll_to_bottom,
            gpu_terminal_find,
            gpu_terminal_selection,
            gpu_terminal_serialize,
            gpu_terminal_turns,
            gpu_terminal_select_turn,
            gpu_terminal_play_lines,
            gpu_terminal_reset,
            gpu_terminal_set_pictures,
            gpu_terminal_paste,
            gpu_terminal_scroll_place,
            gpu_terminal_restore_scroll,
        ])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu_terminal_commands::COMMANDS;
    use crate::gpu_terminal_events::surface_payload;

    #[test]
    fn gt8_the_plugin_serves_exactly_the_commands_the_native_emulator_invokes() {
        let protocol = include_str!("../../src/terminal/nativeProtocol.ts");
        let map = protocol
            .split("export type NativeCommandMap = {")
            .nth(1)
            .and_then(|rest| rest.split("\n};").next())
            .unwrap_or_default();
        let mut invoked: Vec<&str> = map
            .lines()
            .filter_map(|line| line.trim().split(':').next())
            .filter(|name| name.starts_with("gpu_terminal_"))
            .collect();
        invoked.sort_unstable();
        let mut served = COMMANDS.to_vec();
        served.sort_unstable();
        assert_eq!(served, invoked);
    }

    #[test]
    fn gt8_a_missing_terminal_is_not_found_and_a_detached_one_is_gone() {
        let state = GpuTerminal::default();
        assert!(state.0.manager.is_empty().unwrap_or(false));
        let missing = state.with("none", |_| ()).err();
        assert_eq!(missing.map(|error| error.code), Some(code::NOT_FOUND));
    }

    #[test]
    fn gt4_a_surface_text_event_is_user_input_bytes_for_the_active_terminal() {
        let state = GpuTerminal::default();
        state.0.surfaces.lock().unpoisoned().attach("main", "t1");
        let active = state
            .0
            .surfaces
            .lock()
            .unpoisoned()
            .active("main")
            .map(str::to_owned);
        let payload = surface_payload(
            active.as_deref().unwrap_or_default(),
            &native::SurfaceEvent::Text("é".to_owned()),
        );
        assert_eq!(payload.name, "gpu-terminal:input");
        assert_eq!(
            payload.body,
            serde_json::json!({ "terminalId": "t1", "bytes": [195, 169], "userInput": true })
        );
    }
}
