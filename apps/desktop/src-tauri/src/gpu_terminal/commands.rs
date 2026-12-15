//! The frozen `gpu-terminal` Tauri 2 IPC commands (P2 surface-record bookkeeping + backend seam).

use native::gpu_surface::{
    SurfaceRect, ThemePalette, attach_webview_surface, detach_webview_surface,
    set_webview_surface_background, set_webview_surface_focus, set_webview_surface_rect,
};
use rpc::{RpcError, code};
use tauri::{Emitter, Runtime, State, WebviewWindow};

use super::contract::{FontSpec, PlayLineMatch, SerializedScreen, TurnRow};
use super::events::{
    EVENT_FOCUS, EVENT_FRAME, EVENT_ROWS, EVENT_SCROLL, FocusEventPayload, ScrollEventPayload,
};
use super::input::make_input_sink;
use super::state::{GpuTerminalState, is_wry_runtime, map_surface_error};

#[tauri::command(async)]
pub(crate) fn gpu_terminal_attach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
) -> Result<(), RpcError> {
    if terminal_id.is_empty() {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            "terminal_id must not be empty",
        ));
    }
    if is_wry_runtime::<R>() {
        let sink = make_input_sink(window.clone(), terminal_id.clone());
        attach_webview_surface(&window, terminal_id.clone(), rect, dpr, Some(sink))
            .map_err(map_surface_error)?;
    }
    state.attach_surface(&terminal_id, rect, dpr);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_rect<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |record| {
        record.rect = rect;
        record.dpr = dpr;
        record.visible = visible;
        if !visible {
            record.focused = false;
        }
    })?;
    if is_wry_runtime::<R>() {
        set_webview_surface_rect(&window, terminal_id, rect, dpr, visible)
            .map_err(map_surface_error)?;
    }
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_detach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.detach_surface(&terminal_id);
    if is_wry_runtime::<R>() {
        let _ = detach_webview_surface(&window, terminal_id.clone()).map_err(map_surface_error)?;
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
    state.require_surface(&terminal_id, |_| ())?;
    state.backend().write(&terminal_id, &bytes);
    let _ = window.emit(
        EVENT_FRAME,
        serde_json::json!({ "terminalId": terminal_id }),
    );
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
    state.require_surface(&terminal_id, |record| {
        record.cols = cols;
        record.rows = rows;
    })?;
    state.backend().resize(&terminal_id, cols, rows);
    let _ = window.emit(
        EVENT_ROWS,
        serde_json::json!({ "terminalId": terminal_id, "cols": cols, "rows": rows }),
    );
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_theme<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    theme: ThemePalette,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |record| {
        record.theme = Some(theme);
    })?;
    if is_wry_runtime::<R>() {
        set_webview_surface_background(&window, terminal_id.clone(), theme.bg)
            .map_err(map_surface_error)?;
    }
    state.backend().set_theme(&terminal_id, theme);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_set_font(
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
    let spec = FontSpec {
        family,
        size,
        line_height,
    };
    state.require_surface(&terminal_id, |record| {
        record.font = Some(spec.clone());
    })?;
    state.backend().set_font(&terminal_id, &spec);
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_focus<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    focused: bool,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |record| {
        record.focused = focused && record.visible;
    })?;
    let effective = if is_wry_runtime::<R>() {
        set_webview_surface_focus(&window, terminal_id.clone(), focused)
            .map_err(map_surface_error)?
    } else {
        focused
    };
    let _ = window.emit(
        EVENT_FOCUS,
        FocusEventPayload {
            terminal_id,
            focused: effective,
        },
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
    let scroll_offset = state.require_surface(&terminal_id, |record| {
        record.scroll_offset = record.scroll_offset.saturating_add(delta_lines).max(0);
        record.scroll_offset
    })?;
    state.backend().scroll(&terminal_id, delta_lines);
    let _ = window.emit(
        EVENT_SCROLL,
        ScrollEventPayload {
            terminal_id,
            delta_lines,
            scroll_offset,
        },
    );
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_scroll_to_bottom<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |record| {
        record.scroll_offset = 0;
    })?;
    state.backend().scroll_to_bottom(&terminal_id);
    let _ = window.emit(
        EVENT_SCROLL,
        ScrollEventPayload {
            terminal_id,
            delta_lines: 0,
            scroll_offset: 0,
        },
    );
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_find(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    query: String,
    backwards: bool,
) -> Result<bool, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend().find(&terminal_id, &query, backwards))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_selection(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<String, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend().selection(&terminal_id))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_serialize(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<SerializedScreen, RpcError> {
    let (cols, rows) = state.require_surface(&terminal_id, |record| (record.cols, record.rows))?;
    Ok(state.backend().serialize(&terminal_id, cols, rows))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_turns(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<Vec<TurnRow>, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend().turns(&terminal_id))
}

#[tauri::command(async)]
pub(crate) fn gpu_terminal_play_lines(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    printed: Vec<String>,
) -> Result<Vec<PlayLineMatch>, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend().play_lines(&terminal_id, &printed))
}
