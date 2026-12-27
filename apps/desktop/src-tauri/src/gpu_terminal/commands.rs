use std::collections::BTreeMap;

use gpu_terminal_engine::{
    PlayLineMatch, ScrollPlace, SerializedScreen, Size, TerminalEngineEvent, TurnRow,
};
#[cfg(target_os = "macos")]
use native::gpu_surface::{GpuSurfaceHost, set_webview_surface_cursor};
use native::gpu_surface::{
    KeyModifiers, PointerButton, PointerEvent as NativePointerEvent, PointerKind, ReservedKeys,
    SurfaceInputEvent, SurfaceRect as NativeRect, ThemePalette as NativeTheme,
    attach_webview_surface_with_wgpu, detach_webview_surface, set_webview_surface_background,
    set_webview_surface_focus, set_webview_surface_rect, set_webview_surface_reserved_keys,
};
use rpc::{RpcError, code};
use serde::Deserialize;
use tauri::{Runtime, State, WebviewWindow};

use super::events::emit_engine_events;
use super::input::{
    ScrollDeltaUnit, ScrollInput, dispatch_pointer_leave, dispatch_pointer_reset,
    dispatch_scroll_input, dispatch_surface_input,
};
use super::render::schedule_render;
use super::state::{
    GpuTerminalState, capture_snapshot, capture_snapshot_for_events, is_wry_runtime,
    map_engine_error, map_surface_error, to_engine_rect, to_engine_theme, to_native_rgba,
};

#[cfg(target_os = "macos")]
const MAIN_THREAD_DRAW_WAIT: std::time::Duration = std::time::Duration::from_millis(16);

fn has_non_empty_rect(rect: NativeRect) -> bool {
    rect.width.is_finite() && rect.height.is_finite() && rect.width > 0.0 && rect.height > 0.0
}

fn sanitize_dpr(dpr: f64) -> f64 {
    if dpr.is_finite() && dpr > 0.0 {
        dpr.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_prepare(state: State<'_, GpuTerminalState>) -> Result<(), RpcError> {
    state.manager().prepare().map_err(map_engine_error)
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_attach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    rect: NativeRect,
    dpr: f64,
) -> Result<(), RpcError> {
    let safe_dpr = sanitize_dpr(dpr);
    let initial_visible = has_non_empty_rect(rect);
    let handle = state.ensure_session(&terminal_id, safe_dpr)?;
    handle.session().forget_rebuilds();
    if is_wry_runtime::<R>() {
        let sink = state.lanes().open(window.clone(), terminal_id.clone());
        let (metrics, instance, surface) = attach_webview_surface_with_wgpu(
            &window,
            terminal_id.clone(),
            rect,
            safe_dpr,
            Some(sink),
        )
        .map_err(map_surface_error)?;
        let effective_dpr = sanitize_dpr(metrics.scale);
        {
            let mut drawing = handle.drawing();
            drawing
                .attach_raw_surface(instance, surface, to_engine_rect(rect), effective_dpr)
                .map_err(map_engine_error)?;
            if !initial_visible {
                drawing
                    .set_rect(to_engine_rect(rect), effective_dpr, false)
                    .map_err(map_engine_error)?;
            }
        }
        let bg = to_native_rgba(handle.session().theme().bg);
        set_webview_surface_background(&window, terminal_id.clone(), bg)
            .map_err(map_surface_error)?;
    } else {
        handle
            .drawing()
            .set_rect(to_engine_rect(rect), safe_dpr, initial_visible)
            .map_err(map_engine_error)?;
    }
    state.renders().set_visible(&terminal_id, initial_visible);
    if initial_visible {
        schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    }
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
    crop: Option<Size>,
) -> Result<Size, RpcError> {
    let safe_dpr = sanitize_dpr(dpr);
    let effective_visible = visible && has_non_empty_rect(rect);
    let handle = state.require_session(&terminal_id)?;
    state.renders().set_visible(&terminal_id, effective_visible);
    handle
        .drawing()
        .set_crop(crop.unwrap_or(Size { cols: 0, rows: 0 }));
    #[cfg(target_os = "macos")]
    let layer_synced = is_wry_runtime::<R>() && effective_visible;
    #[cfg(target_os = "macos")]
    if layer_synced {
        let session_handle = std::sync::Arc::clone(&handle);
        let renders = std::sync::Arc::clone(state.renders());
        let id = terminal_id.clone();
        let engine_rect = to_engine_rect(rect);
        let outcome = GpuSurfaceHost::sync_webview_rect_with_transaction(
            &window,
            terminal_id.clone(),
            rect,
            safe_dpr,
            true,
            move || {
                let Some(mut drawing) = session_handle.try_drawing_for(MAIN_THREAD_DRAW_WAIT)
                else {
                    return Ok(None);
                };
                let fitted = drawing
                    .set_rect(engine_rect, safe_dpr, true)
                    .map_err(map_engine_error)?;
                let writes = renders.writes();
                let frame = renders.draws(&id).then(|| drawing.render_frame());
                drop(drawing);
                let (events, drawn_writes, render_failed) = match frame {
                    Some(Ok((_stats, frame_events))) => (frame_events, Some(writes), false),
                    Some(Err(error)) => {
                        super::state::engine_failure("render gpu-terminal resize frame", &error);
                        (Vec::new(), None, true)
                    }
                    None => (session_handle.session().drain_events(), None, false),
                };
                let snapshot = super::state::SessionSnapshot {
                    drawn_writes,
                    ..capture_snapshot_for_events(&session_handle.session(), &events)
                };
                Ok::<_, RpcError>(Some((fitted, events, snapshot, render_failed)))
            },
        )
        .map_err(map_surface_error)??;
        if let Some((fitted, events, snapshot, render_failed)) = outcome {
            if state
                .renders()
                .cursor_changed(&terminal_id, snapshot.cursor_rect)
            {
                let _ =
                    set_webview_surface_cursor(&window, terminal_id.clone(), snapshot.cursor_rect);
            }
            emit_engine_events(&window, &terminal_id, events, &snapshot);
            if render_failed {
                schedule_render(&window, state.manager(), state.renders(), &terminal_id);
            }
            return Ok(fitted);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let layer_synced = false;

    if is_wry_runtime::<R>() && !layer_synced {
        set_webview_surface_rect(
            &window,
            terminal_id.clone(),
            rect,
            safe_dpr,
            effective_visible,
        )
        .map_err(map_surface_error)?;
    }

    let fitted = handle
        .drawing()
        .set_rect(to_engine_rect(rect), safe_dpr, effective_visible)
        .map_err(map_engine_error)?;
    let (events, snapshot) = {
        let mut session = handle.session();
        let events = if !effective_visible {
            session.set_focus(false);
            session.drain_events()
        } else {
            Vec::new()
        };
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    if effective_visible {
        schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    }
    Ok(fitted)
}

/// Compresses a hidden Terminal's history until it is shown again or none is left, and returns
/// the bytes it still uses.
#[tauri::command(async)]
pub(crate) fn gpu_terminal_compact(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<u64, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    while state.renders().is_hidden(&terminal_id)
        && handle.session().compress_step().map_err(map_engine_error)?
    {}
    let cached = handle.drawing().cached_bytes();
    let bytes = handle.session().memory_bytes().map_err(map_engine_error)?;
    Ok(bytes.saturating_add(cached))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_detach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    if let Some(handle) = state.manager().get(&terminal_id) {
        let _ = handle.drawing().release_drawables();
    }
    let _ = state.manager().remove(&terminal_id);
    state.renders().drop_slot(&terminal_id);
    state.scrolls().drop_slot(&terminal_id);
    state.lanes().close(&terminal_id);
    if is_wry_runtime::<R>() {
        let _ = detach_webview_surface(&window, terminal_id).map_err(map_surface_error)?;
    }
    Ok(())
}

fn written<'a>(request: &'a tauri::ipc::Request<'_>) -> Result<(String, &'a [u8]), RpcError> {
    let invalid = || {
        RpcError::new(
            code::INVALID_PARAMS,
            "a write takes its bytes as the request body and a `terminal-id` header",
        )
    };
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(invalid());
    };
    let header = request.headers().get("terminal-id").ok_or_else(invalid)?;
    let terminal_id = percent_encoding::percent_decode(header.as_bytes())
        .decode_utf8()
        .map_err(|_| invalid())?;
    Ok((terminal_id.into_owned(), bytes))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_write<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    request: tauri::ipc::Request<'_>,
) -> Result<u64, RpcError> {
    let (terminal_id, bytes) = written(&request)?;
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    let (events, snapshot) = {
        let mut session = handle.session();
        session.write(bytes);
        let events = session.drain_events();
        let snapshot = capture_snapshot_for_events(&session, &events);
        (events, snapshot)
    };
    let write = state.renders().count_write();
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    state.renders().snapshot_written(&terminal_id);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(write)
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
    handle
        .drawing()
        .resize(Size { cols, rows })
        .map_err(map_engine_error)?;
    let (view_rows, snapshot) = {
        let session = handle.session();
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
        let mut session = handle.session();
        session.set_theme(to_engine_theme(theme));
    }
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GpuFontPayload {
    family: String,
    size: f32,
    line_height: f32,
    weight: u16,
    letter_spacing: f32,
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_font<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    font: GpuFontPayload,
) -> Result<Vec<String>, RpcError> {
    let GpuFontPayload {
        family,
        size,
        line_height,
        weight,
        letter_spacing,
    } = font;
    if !size.is_finite()
        || size <= 0.0
        || !line_height.is_finite()
        || line_height <= 0.0
        || !letter_spacing.is_finite()
    {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "font size and line_height must be finite positive numbers, letter_spacing finite",
        ));
    }
    let handle = state.require_session(&terminal_id)?;
    let mut font = handle.session().font().clone();
    font.family = family;
    font.size_pt = size;
    font.line_height = line_height;
    font.weight = weight;
    font.letter_spacing = letter_spacing;
    let missing = {
        let mut drawing = handle.drawing();
        drawing.set_font(font).map_err(map_engine_error)?;
        drawing.missing_families().to_vec()
    };
    let (view_rows, snapshot) = {
        let session = handle.session();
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
    Ok(missing)
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_reserved_keys<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    keys: ReservedKeys,
) -> Result<(), RpcError> {
    state.require_session(&terminal_id)?;
    if is_wry_runtime::<R>() {
        set_webview_surface_reserved_keys(&window, terminal_id, keys).map_err(map_surface_error)?;
    }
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
        let mut session = handle.session();
        session.set_focus(effective);
        let events = session.drain_events();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GpuMousePayload {
    terminal_id: String,
    action: String,
    button: Option<isize>,
    click_count: Option<u32>,
    x: f64,
    y: f64,
    shift: bool,
    control: bool,
    option: bool,
    command: bool,
    delta_y: Option<f64>,
    precise: Option<bool>,
    delta_mode: Option<u8>,
    wheel_events: Option<u32>,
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
    match mouse.action.as_str() {
        "cancel" => {
            dispatch_pointer_reset(
                &window,
                state.manager(),
                state.renders(),
                &mouse.terminal_id,
            );
            return Ok(());
        }
        "leave" => {
            dispatch_pointer_leave(&window, state.manager(), &mouse.terminal_id);
            return Ok(());
        }
        _ => {}
    }
    let event = match mouse.action.as_str() {
        "down" | "up" | "move" => {
            let kind = match mouse.action.as_str() {
                "down" => PointerKind::Down,
                "up" => PointerKind::Up,
                _ if mouse.button.is_some_and(|b| b >= 0) => PointerKind::Dragged,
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
        "scroll" => {
            let delta_y = mouse.delta_y.filter(|v| v.is_finite()).unwrap_or(0.0);
            let unit = match (mouse.delta_mode, mouse.precise) {
                (Some(1), _) => ScrollDeltaUnit::Line,
                (Some(2), _) => ScrollDeltaUnit::Page,
                (None, Some(false)) => ScrollDeltaUnit::CoarseWheel,
                _ => ScrollDeltaUnit::Pixel,
            };
            let scroll_input = ScrollInput {
                delta_y: -delta_y,
                unit,
                wheel_events: mouse.wheel_events.unwrap_or(1),
                x: mouse.x,
                y: mouse.y,
                modifiers: mouse.modifiers(),
            };
            dispatch_scroll_input(
                &window,
                state.manager(),
                state.renders(),
                state.scrolls(),
                &mouse.terminal_id,
                &scroll_input,
            );
            return Ok(());
        }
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
        state.scrolls(),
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
    let (events, moved, snapshot) = {
        let mut session = handle.session();
        let mut events = session.scroll(delta_lines);
        let moved = !events.is_empty();
        if moved {
            events.retain(|event| !matches!(event, TerminalEngineEvent::Frame));
        }
        let snapshot = (!events.is_empty()).then(|| capture_snapshot_for_events(&session, &events));
        (events, moved, snapshot)
    };
    if let Some(snapshot) = snapshot {
        emit_engine_events(&window, &terminal_id, events, &snapshot);
    }
    if moved {
        schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_scroll_to_bottom<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    let handle = state.require_session(&terminal_id)?;
    state.scrolls().clear(&terminal_id);
    let (events, snapshot) = {
        let mut session = handle.session();
        let events = session.scroll_to_bottom();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_selection(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<String, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.session();
    Ok(session.selection())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_serialize(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<SerializedScreen, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.session();
    Ok(session.serialize())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_turns(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<Vec<TurnRow>, RpcError> {
    let handle = state.require_session(&terminal_id)?;
    let session = handle.session();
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
        let mut session = handle.session();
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
    let mut session = handle.session();
    session.set_printed_commands(printed);
    Ok(session.play_lines())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_reset<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    let handle = state.ensure_session(&terminal_id, 1.0)?;
    state.scrolls().clear(&terminal_id);
    state.renders().await_snapshot(&terminal_id);
    let (events, snapshot) = {
        let mut session = handle.session();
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
    let mut session = handle.session();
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
        let mut session = handle.session();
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
    let session = handle.session();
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
    state.scrolls().clear(&terminal_id);
    let (events, snapshot) = {
        let mut session = handle.session();
        let events = session.restore_scroll(&place);
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(&window, &terminal_id, events, &snapshot);
    schedule_render(&window, state.manager(), state.renders(), &terminal_id);
    Ok(())
}
