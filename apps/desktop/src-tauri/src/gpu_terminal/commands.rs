//! The frozen `gpu-terminal` Tauri 2 IPC commands: attach/detach native Metal surfaces and
//! drive the live `gpu-terminal-engine` sessions behind them.

use std::collections::BTreeMap;

use gpu_terminal_engine::{
    PlayLineMatch, ScrollPlace, SerializedScreen, Size, TerminalEngineEvent, TurnRow,
};
use native::gpu_surface::{
    KeyModifiers, PointerButton, PointerEvent as NativePointerEvent,
    PointerKind, ScrollEvent as NativeScrollEvent, SurfaceInputEvent,
    SurfaceRect as NativeRect, ThemePalette as NativeTheme, attach_webview_surface_with_wgpu,
    detach_webview_surface, set_webview_surface_background, set_webview_surface_focus,
    set_webview_surface_rect,
};
use rpc::{RpcError, code};
use serde::Deserialize;
use tauri::{Runtime, State, WebviewWindow};

use crate::Unpoisoned;

use super::events::emit_engine_events;
use super::input::{dispatch_surface_input, make_input_sink};
use super::render::schedule_render;
use super::state::{
    GpuTerminalState, capture_snapshot, is_wry_runtime, map_engine_error, map_surface_error,
    to_engine_rect, to_engine_theme, to_native_rgba,
};

#[tauri::command(async)]
pub(crate) fn gpu_terminal_attach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    rect: NativeRect,
    dpr: f64,
) -> Result<(), RpcError> {
    let handle = state.ensure_session(&terminal_id, dpr)?;
    if is_wry_runtime::<R>() {
        let sink = make_input_sink(
            window.clone(),
            state.manager().clone(),
            state.renders().clone(),
            terminal_id.clone(),
        );
        let (_metrics, instance, surface) =
            attach_webview_surface_with_wgpu(&window, terminal_id.clone(), rect, dpr, Some(sink))
                .map_err(map_surface_error)?;
        let bg = {
            let mut session = handle.lock().unpoisoned();
            session
                .attach_raw_surface(instance, surface, to_engine_rect(rect), dpr)
                .map_err(map_engine_error)?;
            to_native_rgba(session.backend().theme().bg)
        };
        set_webview_surface_background(&window, terminal_id.clone(), bg)
            .map_err(map_surface_error)?;
    } else {
        let mut session = handle.lock().unpoisoned();
        session
            .set_rect(to_engine_rect(rect), dpr, true)
            .map_err(map_engine_error)?;
    }
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_rect<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    rect: NativeRect,
    dpr: f64,
    visible: bool,
) -> Result<Size, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    if is_wry_runtime::<R>() {
        set_webview_surface_rect(&window, terminal_id.clone(), rect, dpr, visible)
            .map_err(map_surface_error)?;
    }
    let fitted = {
        let mut session = handle.lock().unpoisoned();
        let fitted = session
            .set_rect(to_engine_rect(rect), dpr, visible)
            .map_err(map_engine_error)?;
        if !visible {
            let _ = session.set_focus(false);
        }
        fitted
    };
    if visible {
        schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    }
    Ok(fitted)
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_detach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    // Drop the session and its wgpu::Surface first before removing the NSView from the window.
    if let Ok(Some(handle)) = state.manager().remove(&terminal_id) {
        let mut session = handle.lock().unpoisoned();
        let _ = session.detach_surface();
    }
    state.renders().drop_slot(&terminal_id);
    if is_wry_runtime::<R>() {
        let _ = detach_webview_surface(&window, terminal_id).map_err(map_surface_error)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_write<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    bytes: Vec<u8>,
) -> Result<(), RpcError> {
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.write(&bytes);
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_resize<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), RpcError> {
    if cols == 0 || rows == 0 {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "terminal cols and rows must be positive",
        ));
    }
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    let (view_rows, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        session.resize(cols, rows).map_err(map_engine_error)?;
        let view_rows = session.view_rows();
        let snapshot = capture_snapshot(&session);
        (view_rows, snapshot)
    };
    emit_engine_events(
        &window,
        &terminal_id,
        vec![TerminalEngineEvent::Rows(view_rows)],
        &snapshot,
    );
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_theme<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    theme: NativeTheme,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    if is_wry_runtime::<R>() {
        set_webview_surface_background(&window, terminal_id.clone(), theme.bg)
            .map_err(map_surface_error)?;
    }
    {
        let mut session = handle.lock().unpoisoned();
        session.set_theme(to_engine_theme(theme));
    }
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_font<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    family: String,
    size: f32,
    line_height: f32,
) -> Result<(), RpcError> {
    if !size.is_finite() || size <= 0.0 || !line_height.is_finite() || line_height <= 0.0 {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "font size and line_height must be finite positive numbers",
        ));
    }
    let handle = state.require_session(&terminal_id)?;
    let (view_rows, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let mut font = session.backend().font().clone();
        font.family = family;
        font.size_pt = size;
        font.line_height = line_height;
        let _ = session.set_font(font).map_err(map_engine_error)?;
        let view_rows = session.view_rows();
        let snapshot = capture_snapshot(&session);
        (view_rows, snapshot)
    };
    emit_engine_events(
        &window,
        &terminal_id,
        vec![TerminalEngineEvent::Rows(view_rows)],
        &snapshot,
    );
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_focus<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    focused: bool,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let effective = if is_wry_runtime::<R>() {
        set_webview_surface_focus(&window, terminal_id.clone(), focused)
            .map_err(map_surface_error)?
    } else {
        focused
    };
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.set_focus(effective);
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

/// One mouse/pointer event forwarded from the DOM hole over the native surface.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GpuMousePayload {
    terminal_id: String,
    /// `down`, `move`, `up`, or `scroll`.
    action: String,
    /// `MouseEvent.button`: 0 left, 1 middle, 2 right, 3+ back/forward, -1 on a move with none.
    button: Option<isize>,
    /// `MouseEvent.detail` click count for double/triple click selection.
    click_count: Option<u32>,
    /// Surface-local CSS pixels from the hole's top-left.
    x: f64,
    y: f64,
    shift: bool,
    control: bool,
    option: bool,
    command: bool,
    /// Wheel deltas only, in DOM sign (positive scrolls down); converted to AppKit sign below.
    delta_x: Option<f64>,
    delta_y: Option<f64>,
    precise: Option<bool>,
}

impl GpuMousePayload {
    fn modifiers(&self) -> KeyModifiers {
        KeyModifiers {
            shift: self.shift,
            control: self.control,
            option: self.option,
            command: self.command,
            caps_lock: false,
        }
    }
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_mouse<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    mouse: GpuMousePayload,
) -> Result<(), RpcError> {
    if !(mouse.x.is_finite() && mouse.y.is_finite()) {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "mouse x and y must be finite",
        ));
    }
    let event = match mouse.action.as_str() {
        "down" | "up" | "move" => {
            let kind = match mouse.action.as_str() {
                "down" => PointerKind::Down,
                "up" => PointerKind::Up,
                _ => PointerKind::Moved,
            };
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let button = match mouse.button {
                Some(0) => PointerButton::Left,
                Some(1) => PointerButton::Middle,
                Some(2) => PointerButton::Right,
                Some(other) if other >= 0 => PointerButton::Other(other),
                Some(_) | None => PointerButton::Left,
            };
            SurfaceInputEvent::Pointer(NativePointerEvent {
                kind,
                button,
                x: mouse.x,
                y: mouse.y,
                click_count: isize::try_from(mouse.click_count.unwrap_or(1)).unwrap_or(1),
                modifiers: mouse.modifiers(),
            })
        }
        "scroll" => SurfaceInputEvent::Scroll(NativeScrollEvent {
            // AppKit scrolls up into history on positive deltas; the DOM scrolls down on them.
            delta_x: -mouse.delta_x.unwrap_or_default(),
            delta_y: -mouse.delta_y.unwrap_or_default(),
            has_precise_scrolling_deltas: mouse.precise.unwrap_or(true),
            x: mouse.x,
            y: mouse.y,
            modifiers: mouse.modifiers(),
        }),
        other => {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("unknown gpu-terminal mouse action `{other}`"),
            ));
        }
    };
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        &mouse.terminal_id,
        event,
    );
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_scroll<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    delta_lines: i32,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.scroll(delta_lines);
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_scroll_to_bottom<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.scroll_to_bottom();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_find<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    query: String,
    backwards: bool,
) -> Result<bool, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let matched = {
        let mut session = handle.lock().unpoisoned();
        session.find(&query, backwards)
    };
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(matched)
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_selection(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<String, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.lock().unpoisoned();
    Ok(session.selection())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_serialize(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<SerializedScreen, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.lock().unpoisoned();
    Ok(session.serialize())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_turns(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<Vec<TurnRow>, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.lock().unpoisoned();
    Ok(session.turns())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_select_turn<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    index: usize,
    extend: bool,
) -> Result<String, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let selection = {
        let mut session = handle.lock().unpoisoned();
        let _ = session.select_turn(index, extend);
        session.selection()
    };
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(selection)
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_play_lines(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    printed: Vec<String>,
) -> Result<Vec<PlayLineMatch>, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.lock().unpoisoned();
    Ok(session.play_lines(&printed))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_reset<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.reset();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_pictures(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    pictures: Option<BTreeMap<String, String>>,
) -> Result<(), RpcError> {
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    let mut session = handle.lock().unpoisoned();
    session.set_pictures(pictures.as_ref());
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_paste<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    text: String,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.paste(&text).map_err(map_engine_error)?;
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_scroll_place(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<Option<ScrollPlace>, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.lock().unpoisoned();
    Ok(session.scroll_place())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_restore_scroll<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    place: ScrollPlace,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let (events, snapshot) = {
        let mut session = handle.lock().unpoisoned();
        let events = session.restore_scroll(&place);
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}
