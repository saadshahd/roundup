//! Feature-gated (`gpu-terminal`) Tauri plugin exposing the frozen Wave 1 native GPU terminal IPC
//! commands and bridging AppKit surface events back to the invoking webview.

use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use native::gpu_surface::{
    InputSink, SurfaceInputEvent, SurfaceRect, ThemePalette, attach_webview_surface,
    detach_webview_surface, set_webview_surface_background, set_webview_surface_focus,
    set_webview_surface_rect,
};
use rpc::{RpcError, code};
use serde::{Deserialize, Serialize};
use tauri::ipc::CapabilityBuilder;
use tauri::plugin::TauriPlugin;
use tauri::{Emitter, Manager, Runtime, State, WebviewWindow};

use crate::Unpoisoned;

/// Frozen webview event names emitted by the native GPU terminal bridge.
pub const EVENT_INPUT: &str = "gpu-terminal:input";
pub const EVENT_LINK: &str = "gpu-terminal:link";
pub const EVENT_FRAME: &str = "gpu-terminal:frame";
pub const EVENT_ROWS: &str = "gpu-terminal:rows";
pub const EVENT_SCROLL: &str = "gpu-terminal:scroll";
pub const EVENT_FOCUS: &str = "gpu-terminal:focus";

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

/// Font configuration forwarded to the native glyph rasterizer (P3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontSpec {
    pub family: String,
    pub size: f32,
    pub line_height: f32,
}

/// Serialized terminal screen snapshot matching `Emulator.serialize()` (`cols`, `rows`, `data`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SerializedScreen {
    pub cols: u16,
    pub rows: u16,
    pub data: String,
}

/// Shell command turn row range matching `TurnRows` (`U514`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnRow {
    pub first: u32,
    pub last: u32,
    pub exit: Option<i32>,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

/// Printed command match on the active viewport matching `PlayLine` (`U7889a`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayLineMatch {
    pub row: u32,
    pub span: u32,
    pub command: String,
}

/// Payload emitted on `gpu-terminal:input`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InputEventPayload {
    terminal_id: String,
    event: SurfaceInputEvent,
}

/// Payload emitted on `gpu-terminal:focus`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct FocusEventPayload {
    terminal_id: String,
    focused: bool,
}

/// Payload emitted on `gpu-terminal:scroll`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ScrollEventPayload {
    terminal_id: String,
    delta_lines: i32,
    scroll_offset: i32,
}

/// Pluggable Wave 2 backend seam for P1 (`libghostty-vt`) + P3 (`wgpu` + `cosmic-text`) + P4 (VT
/// protocol parity). P2 registers `StubBackend` so all 15 commands operate cleanly before Wave 2
/// integration.
pub trait TerminalBackend: Send + Sync + 'static {
    fn attach(&self, _terminal_id: &str, _rect: SurfaceRect, _dpr: f64) {}
    fn detach(&self, _terminal_id: &str) {}
    fn write(&self, _terminal_id: &str, _bytes: &[u8]) {}
    fn resize(&self, _terminal_id: &str, _cols: u16, _rows: u16) {}
    fn set_theme(&self, _terminal_id: &str, _theme: ThemePalette) {}
    fn set_font(&self, _terminal_id: &str, _font: &FontSpec) {}
    fn scroll(&self, _terminal_id: &str, _delta_lines: i32) {}
    fn scroll_to_bottom(&self, _terminal_id: &str) {}
    fn find(&self, _terminal_id: &str, _query: &str, _backwards: bool) -> bool {
        false
    }
    fn selection(&self, _terminal_id: &str) -> String {
        String::new()
    }
    fn serialize(&self, _terminal_id: &str, cols: u16, rows: u16) -> SerializedScreen {
        SerializedScreen {
            cols,
            rows,
            data: String::new(),
        }
    }
    fn turns(&self, _terminal_id: &str) -> Vec<TurnRow> {
        Vec::new()
    }
    fn play_lines(&self, _terminal_id: &str, _printed: &[String]) -> Vec<PlayLineMatch> {
        Vec::new()
    }
}

struct StubBackend;
impl TerminalBackend for StubBackend {}

#[derive(Clone, Debug)]
struct SurfaceRecord {
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
    cols: u16,
    rows: u16,
    theme: Option<ThemePalette>,
    font: Option<FontSpec>,
    focused: bool,
    scroll_offset: i32,
}

impl SurfaceRecord {
    fn new(rect: SurfaceRect, dpr: f64) -> Self {
        Self {
            rect,
            dpr,
            visible: true,
            cols: 80,
            rows: 24,
            theme: None,
            font: None,
            focused: false,
            scroll_offset: 0,
        }
    }
}

/// Managed Tauri state holding attached native terminal surfaces and the pluggable VT backend.
pub struct GpuTerminalState {
    surfaces: Mutex<HashMap<String, SurfaceRecord>>,
    backend: Arc<dyn TerminalBackend>,
}

impl Default for GpuTerminalState {
    fn default() -> Self {
        Self {
            surfaces: Mutex::new(HashMap::new()),
            backend: Arc::new(StubBackend),
        }
    }
}

impl GpuTerminalState {
    /// Construct state with a concrete Wave 2 backend (`libghostty-vt` + `wgpu` renderer).
    pub fn with_backend(backend: Arc<dyn TerminalBackend>) -> Self {
        Self {
            surfaces: Mutex::new(HashMap::new()),
            backend,
        }
    }

    fn require_surface<T>(
        &self,
        terminal_id: &str,
        f: impl FnOnce(&mut SurfaceRecord) -> T,
    ) -> Result<T, RpcError> {
        let mut surfaces = self.surfaces.lock().unpoisoned();
        let record = surfaces.get_mut(terminal_id).ok_or_else(|| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("GPU terminal `{terminal_id}` is not attached"),
            )
        })?;
        Ok(f(record))
    }
}

fn is_wry_runtime<R: Runtime>() -> bool {
    TypeId::of::<R>() == TypeId::of::<tauri::Wry>()
}

fn make_input_sink<R: Runtime>(window: WebviewWindow<R>, terminal_id: String) -> InputSink {
    Arc::new(move |event| match event {
        SurfaceInputEvent::FocusChanged { focused } => {
            if let Err(error) = window.emit(
                EVENT_FOCUS,
                FocusEventPayload {
                    terminal_id: terminal_id.clone(),
                    focused,
                },
            ) {
                crate::diagnostics::failure("emit gpu-terminal focus", &error);
            }
        }
        SurfaceInputEvent::Scroll(scroll) => {
            let delta_lines = scroll.delta_y.round() as i32;
            if let Err(error) = window.emit(
                EVENT_SCROLL,
                ScrollEventPayload {
                    terminal_id: terminal_id.clone(),
                    delta_lines,
                    scroll_offset: 0,
                },
            ) {
                crate::diagnostics::failure("emit gpu-terminal scroll", &error);
            }
            if let Err(error) = window.emit(
                EVENT_INPUT,
                InputEventPayload {
                    terminal_id: terminal_id.clone(),
                    event: SurfaceInputEvent::Scroll(scroll),
                },
            ) {
                crate::diagnostics::failure("emit gpu-terminal scroll input", &error);
            }
        }
        other => {
            if let Err(error) = window.emit(
                EVENT_INPUT,
                InputEventPayload {
                    terminal_id: terminal_id.clone(),
                    event: other,
                },
            ) {
                crate::diagnostics::failure("emit gpu-terminal input", &error);
            }
        }
    })
}

fn map_surface_error(error: native::gpu_surface::SurfaceError) -> RpcError {
    RpcError::new(code::INTERNAL, error.to_string())
}

#[tauri::command(async)]
fn gpu_terminal_attach<R: Runtime>(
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
    state
        .surfaces
        .lock()
        .unpoisoned()
        .insert(terminal_id.clone(), SurfaceRecord::new(rect, dpr));
    state.backend.attach(&terminal_id, rect, dpr);
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_set_rect<R: Runtime>(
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
fn gpu_terminal_detach<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.surfaces.lock().unpoisoned().remove(&terminal_id);
    if is_wry_runtime::<R>() {
        let _ = detach_webview_surface(&window, terminal_id.clone()).map_err(map_surface_error)?;
    }
    state.backend.detach(&terminal_id);
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_write<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    bytes: Vec<u8>,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    state.backend.write(&terminal_id, &bytes);
    let _ = window.emit(
        EVENT_FRAME,
        serde_json::json!({ "terminalId": terminal_id }),
    );
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_resize<R: Runtime>(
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
    state.backend.resize(&terminal_id, cols, rows);
    let _ = window.emit(
        EVENT_ROWS,
        serde_json::json!({ "terminalId": terminal_id, "cols": cols, "rows": rows }),
    );
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_set_theme<R: Runtime>(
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
    state.backend.set_theme(&terminal_id, theme);
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_set_font(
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
    state.backend.set_font(&terminal_id, &spec);
    Ok(())
}

#[tauri::command(async)]
fn gpu_terminal_focus<R: Runtime>(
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
fn gpu_terminal_scroll<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    delta_lines: i32,
) -> Result<(), RpcError> {
    let scroll_offset = state.require_surface(&terminal_id, |record| {
        record.scroll_offset = record.scroll_offset.saturating_add(delta_lines).max(0);
        record.scroll_offset
    })?;
    state.backend.scroll(&terminal_id, delta_lines);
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
fn gpu_terminal_scroll_to_bottom<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<(), RpcError> {
    state.require_surface(&terminal_id, |record| {
        record.scroll_offset = 0;
    })?;
    state.backend.scroll_to_bottom(&terminal_id);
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
fn gpu_terminal_find(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    query: String,
    backwards: bool,
) -> Result<bool, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend.find(&terminal_id, &query, backwards))
}

#[tauri::command(async)]
fn gpu_terminal_selection(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<String, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend.selection(&terminal_id))
}

#[tauri::command(async)]
fn gpu_terminal_serialize(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<SerializedScreen, RpcError> {
    let (cols, rows) = state.require_surface(&terminal_id, |record| (record.cols, record.rows))?;
    Ok(state.backend.serialize(&terminal_id, cols, rows))
}

#[tauri::command(async)]
fn gpu_terminal_turns(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
) -> Result<Vec<TurnRow>, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend.turns(&terminal_id))
}

#[tauri::command(async)]
fn gpu_terminal_play_lines(
    state: State<'_, GpuTerminalState>,
    terminal_id: String,
    printed: Vec<String>,
) -> Result<Vec<PlayLineMatch>, RpcError> {
    state.require_surface(&terminal_id, |_| ())?;
    Ok(state.backend.play_lines(&terminal_id, &printed))
}

/// Build the `gpu-terminal` Tauri plugin with all 15 frozen IPC commands and runtime capability
/// grants (scoped to feature `gpu-terminal` so default builds stay unchanged).
pub(crate) fn plugin<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new(PLUGIN_NAME)
        .setup(|app, _| {
            app.manage(GpuTerminalState::default());
            let mut capability = CapabilityBuilder::new(PLUGIN_NAME).window("*");
            for permission in PLUGIN_PERMISSIONS {
                capability = capability.permission(permission);
            }
            app.add_capability(capability)?;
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
            gpu_terminal_scroll,
            gpu_terminal_scroll_to_bottom,
            gpu_terminal_find,
            gpu_terminal_selection,
            gpu_terminal_serialize,
            gpu_terminal_turns,
            gpu_terminal_play_lines,
        ])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn invoke(
        window: &WebviewWindow<tauri::test::MockRuntime>,
        cmd: &str,
        body: Value,
    ) -> Result<Value, Value> {
        let response = tauri::test::get_ipc_response(
            window,
            tauri::webview::InvokeRequest {
                cmd: format!("plugin:{PLUGIN_NAME}|{cmd}"),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: match "tauri://localhost".parse() {
                    Ok(url) => url,
                    Err(err) => unreachable!("valid static url: {err}"),
                },
                body: tauri::ipc::InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )?;
        match response {
            tauri::ipc::InvokeResponseBody::Json(raw) => Ok(match serde_json::from_str(&raw) {
                Ok(val) => val,
                Err(err) => unreachable!("valid ipc json: {err}"),
            }),
            tauri::ipc::InvokeResponseBody::Raw(_) => Ok(Value::Null),
        }
    }

    fn test_window() -> (
        tauri::App<tauri::test::MockRuntime>,
        WebviewWindow<tauri::test::MockRuntime>,
    ) {
        let app = match tauri::test::mock_builder()
            .plugin(plugin())
            .build(crate::context())
        {
            Ok(app) => app,
            Err(err) => unreachable!("mock app build failed: {err}"),
        };
        let window =
            match tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
                .build()
            {
                Ok(w) => w,
                Err(err) => unreachable!("mock window build failed: {err}"),
            };
        (app, window)
    }

    #[test]
    fn p2_all_fifteen_frozen_gpu_terminal_commands_roundtrip() {
        let (_app, window) = test_window();
        let rect = json!({ "x": 120.0, "y": 40.0, "width": 900.0, "height": 600.0 });
        let rgba = json!({ "r": 24, "g": 26, "b": 30, "a": 255 });
        let theme = json!({
            "fg": { "r": 235, "g": 238, "b": 242, "a": 255 },
            "bg": rgba,
            "cursor": { "r": 92, "g": 199, "b": 181, "a": 255 },
            "selectionBg": { "r": 60, "g": 90, "b": 120, "a": 160 },
            "selectionFg": null,
            "ansi": vec![rgba; 16],
        });

        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_attach",
                json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0 })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_set_rect",
                json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0, "visible": true })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_resize",
                json!({ "terminalId": "t1", "cols": 120, "rows": 40 })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_write",
                json!({ "terminalId": "t1", "bytes": [104, 105] })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_set_theme",
                json!({ "terminalId": "t1", "theme": theme })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_set_font",
                json!({ "terminalId": "t1", "family": "JetBrains Mono", "size": 13.0, "lineHeight": 1.35 })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_focus",
                json!({ "terminalId": "t1", "focused": true })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_scroll",
                json!({ "terminalId": "t1", "deltaLines": 5 })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_scroll_to_bottom",
                json!({ "terminalId": "t1" })
            ),
            Ok(Value::Null)
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_find",
                json!({ "terminalId": "t1", "query": "hello", "backwards": false })
            ),
            Ok(json!(false))
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_selection",
                json!({ "terminalId": "t1" })
            ),
            Ok(json!(""))
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_serialize",
                json!({ "terminalId": "t1" })
            ),
            Ok(json!({ "cols": 120, "rows": 40, "data": "" }))
        );
        assert_eq!(
            invoke(&window, "gpu_terminal_turns", json!({ "terminalId": "t1" })),
            Ok(json!([]))
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_play_lines",
                json!({ "terminalId": "t1", "printed": ["cargo test"] })
            ),
            Ok(json!([]))
        );
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_detach",
                json!({ "terminalId": "t1" })
            ),
            Ok(Value::Null)
        );
        assert!(
            invoke(
                &window,
                "gpu_terminal_serialize",
                json!({ "terminalId": "t1" })
            )
            .is_err(),
            "detached surface must reject subsequent calls"
        );
    }
}
