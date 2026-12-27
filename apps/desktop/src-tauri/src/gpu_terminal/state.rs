use std::any::TypeId;
use std::sync::Arc;

use gpu_terminal_engine::{
    EngineError, FontConfig, GpuTerminal, GpuTerminalManager, GpuTerminalSession,
    Rgba as EngineRgba, ScrollPlace, Size, SurfaceRect as EngineRect, TerminalEngineEvent,
    ThemePalette as EngineTheme, default_theme_palette,
};
use native::gpu_surface::{
    CursorRect, Rgba as NativeRgba, SurfaceError, SurfaceRect as NativeRect,
    ThemePalette as NativeTheme, wgpu_instance,
};
use rpc::{RpcError, code};
use tauri::{AppHandle, Manager, Runtime};

use super::input::ScrollAccumulators;
use super::native_events::NativeEventLanes;
use super::render::RenderCoalescer;

pub(super) fn map_surface_error(error: SurfaceError) -> RpcError {
    RpcError::new(code::INTERNAL, error.to_string())
}

pub(super) fn map_engine_error(error: EngineError) -> RpcError {
    match error {
        EngineError::NotFound(id) => RpcError::new(
            code::INVALID_PARAMS,
            format!("GPU terminal `{id}` is not attached"),
        ),
        other => RpcError::new(code::INTERNAL, other.to_string()),
    }
}

pub(super) fn engine_failure(operation: &'static str, error: &EngineError) {
    let cause = match error {
        EngineError::Vt(_) => "VT engine error",
        EngineError::Render(_) => "GPU renderer error",
        EngineError::NotFound(_) => "terminal session not found",
        EngineError::LockPoisoned(_) => "terminal session lock poisoned",
        EngineError::Encode(_) => "engine encode error",
    };
    let _ = crate::diagnostics::report(operation, cause);
}

pub(super) fn is_wry_runtime<R: Runtime>() -> bool {
    TypeId::of::<R>() == TypeId::of::<tauri::Wry>()
}

pub(super) fn to_engine_rect(rect: NativeRect) -> EngineRect {
    EngineRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

pub(super) fn to_engine_rgba(c: NativeRgba) -> EngineRgba {
    EngineRgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

pub(super) fn to_native_rgba(c: EngineRgba) -> NativeRgba {
    NativeRgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

pub(super) fn to_engine_theme(theme: NativeTheme) -> EngineTheme {
    let mut ansi = [EngineRgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    }; 16];
    for (dst, src) in ansi.iter_mut().zip(theme.ansi.iter()) {
        *dst = to_engine_rgba(*src);
    }
    EngineTheme {
        fg: to_engine_rgba(theme.fg),
        bg: to_engine_rgba(theme.bg),
        cursor: to_engine_rgba(theme.cursor),
        selection_bg: to_engine_rgba(theme.selection_bg),
        selection_fg: theme.selection_fg.map(to_engine_rgba),
        ansi,
    }
}

type Clipboard = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub struct GpuTerminalState {
    clipboard: Clipboard,
    manager: Arc<GpuTerminalManager>,
    renders: Arc<RenderCoalescer>,
    scrolls: Arc<ScrollAccumulators>,
    lanes: NativeEventLanes,
}

pub(super) fn app_clipboard<R: Runtime>(app: &AppHandle<R>) -> Clipboard {
    let app = app.clone();
    Arc::new(move |text| {
        let written = app
            .try_state::<tauri_plugin_clipboard_manager::Clipboard<R>>()
            .is_some_and(|clipboard| clipboard.write_text(text).is_ok());
        if !written {
            crate::diagnostics::report("copy a program's text", "the clipboard refused it");
        }
        written
    })
}

impl GpuTerminalState {
    pub(super) fn new(clipboard: Clipboard) -> Self {
        Self {
            clipboard,
            manager: Arc::new(GpuTerminalManager::on_instance(wgpu_instance)),
            renders: Arc::new(RenderCoalescer::default()),
            scrolls: Arc::new(ScrollAccumulators::default()),
            lanes: NativeEventLanes::default(),
        }
    }

    pub(super) fn manager(&self) -> &Arc<GpuTerminalManager> {
        &self.manager
    }

    pub(super) fn renders(&self) -> &Arc<RenderCoalescer> {
        &self.renders
    }

    pub(super) fn scrolls(&self) -> &Arc<ScrollAccumulators> {
        &self.scrolls
    }

    pub(super) fn lanes(&self) -> &NativeEventLanes {
        &self.lanes
    }

    pub(super) fn ensure_session(
        &self,
        terminal_id: &str,
        dpr: f64,
    ) -> Result<Arc<GpuTerminal>, RpcError> {
        if terminal_id.is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "terminal_id must not be empty",
            ));
        }
        if let Some(existing) = self.manager.get(terminal_id) {
            return Ok(existing);
        }
        let mut font = FontConfig::default();
        if dpr.is_finite() && dpr > 0.0 {
            font.dpr = dpr as f32;
        }
        let handle = self
            .manager
            .create_headless(
                terminal_id,
                Size {
                    cols: super::DEFAULT_COLS,
                    rows: super::DEFAULT_ROWS,
                },
                font,
                default_theme_palette(),
            )
            .map_err(map_engine_error)?;
        let clipboard = Arc::clone(&self.clipboard);
        handle
            .session()
            .set_clipboard_writer(Box::new(move |text| clipboard(text)));
        Ok(handle)
    }

    pub(super) fn require_session(&self, terminal_id: &str) -> Result<Arc<GpuTerminal>, RpcError> {
        self.manager.get(terminal_id).ok_or_else(|| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("GPU terminal `{terminal_id}` is not attached"),
            )
        })
    }
}

pub(super) struct SessionSnapshot {
    pub(super) selection: String,
    pub(super) is_at_bottom: bool,
    pub(super) scroll_place: Option<ScrollPlace>,
    pub(super) cell_width_css: f64,
    pub(super) cursor_rect: CursorRect,
    pub(super) drawn_writes: Option<u64>,
    pub(super) cursor_keys: bool,
}

pub(super) fn capture_snapshot_for_events(
    session: &GpuTerminalSession,
    events: &[TerminalEngineEvent],
) -> SessionSnapshot {
    let needs_selection = events
        .iter()
        .any(|event| matches!(event, TerminalEngineEvent::Frame));
    let needs_scroll_place = events
        .iter()
        .any(|event| matches!(event, TerminalEngineEvent::Scroll(_)));
    let metrics = session.cell_metrics();
    let dpr = f64::from(metrics.dpr).max(1.0);
    let (cx, cy, cw, ch) = session.cursor_rect_css();
    SessionSnapshot {
        selection: if needs_selection {
            session.selection()
        } else {
            String::new()
        },
        is_at_bottom: session.is_at_bottom(),
        scroll_place: if needs_scroll_place {
            session.scroll_place()
        } else {
            None
        },
        cell_width_css: f64::from(metrics.cell_width_px) / dpr,
        cursor_rect: CursorRect {
            x: cx,
            y: cy,
            width: cw,
            height: ch,
        },
        drawn_writes: None,
        cursor_keys: session.cursor_keys(),
    }
}

pub(super) fn capture_snapshot(session: &GpuTerminalSession) -> SessionSnapshot {
    let metrics = session.cell_metrics();
    let dpr = f64::from(metrics.dpr).max(1.0);
    let (cx, cy, cw, ch) = session.cursor_rect_css();
    SessionSnapshot {
        selection: session.selection(),
        is_at_bottom: session.is_at_bottom(),
        scroll_place: session.scroll_place(),
        cell_width_css: f64::from(metrics.cell_width_px) / dpr,
        cursor_rect: CursorRect {
            x: cx,
            y: cy,
            width: cw,
            height: ch,
        },
        drawn_writes: None,
        cursor_keys: session.cursor_keys(),
    }
}
