//! Managed Tauri state for the `gpu-terminal` plugin: per-terminal surface records and the
//! pluggable Wave 2 backend seam.

use std::any::TypeId;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use native::gpu_surface::{SurfaceRect, ThemePalette};
use rpc::{RpcError, code};
use tauri::Runtime;

use crate::Unpoisoned;

use super::contract::{FontSpec, PlayLineMatch, SerializedScreen, TurnRow};

pub(super) fn map_surface_error(error: native::gpu_surface::SurfaceError) -> RpcError {
    RpcError::new(code::INTERNAL, error.to_string())
}

pub(super) fn is_wry_runtime<R: Runtime>() -> bool {
    TypeId::of::<R>() == TypeId::of::<tauri::Wry>()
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

pub(super) struct StubBackend;
impl TerminalBackend for StubBackend {}

#[derive(Clone, Debug)]
pub(super) struct SurfaceRecord {
    pub(super) rect: SurfaceRect,
    pub(super) dpr: f64,
    pub(super) visible: bool,
    pub(super) cols: u16,
    pub(super) rows: u16,
    pub(super) theme: Option<ThemePalette>,
    pub(super) font: Option<FontSpec>,
    pub(super) focused: bool,
    pub(super) scroll_offset: i32,
}

impl SurfaceRecord {
    pub(super) fn new(rect: SurfaceRect, dpr: f64) -> Self {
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

    pub(super) fn attach_surface(&self, terminal_id: &str, rect: SurfaceRect, dpr: f64) {
        self.surfaces
            .lock()
            .unpoisoned()
            .insert(terminal_id.to_owned(), SurfaceRecord::new(rect, dpr));
        self.backend.attach(terminal_id, rect, dpr);
    }

    pub(super) fn detach_surface(&self, terminal_id: &str) {
        self.surfaces.lock().unpoisoned().remove(terminal_id);
        self.backend.detach(terminal_id);
    }

    pub(super) fn backend(&self) -> &dyn TerminalBackend {
        &*self.backend
    }

    pub(super) fn require_surface<T>(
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
