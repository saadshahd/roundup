use ghostty_vt::{Key, KeyAction, Mods, MouseAction, MouseButton};
use gpu_renderer::{CellMetrics, FontConfig, FrameSnapshot, FrameStats, GpuTerminalRenderer};
use gpu_terminal_host::contract::{
    PlayLineMatch, SerializedScreen, Size, TerminalBackend, ThemePalette,
};
use gpu_terminal_host::play_lines;

use crate::EngineError;
use crate::backend::{GhosttyBackend, MouseGeometry};
use crate::events::TerminalEngineEvent;

pub struct GpuTerminalSession {
    backend: GhosttyBackend,
    renderer: GpuTerminalRenderer,
    font: FontConfig,
    size: Size,
    printed: Vec<String>,
}

fn pixels(size: Size, metrics: CellMetrics) -> (u32, u32) {
    let px = |count: u16, cell: f32| (f32::from(count.max(1)) * cell).ceil().max(1.0) as u32;
    (
        px(size.cols, metrics.cell_width_px),
        px(size.rows, metrics.cell_height_px),
    )
}

impl GpuTerminalSession {
    pub fn new_headless(
        size: Size,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        let mut renderer = GpuTerminalRenderer::new_headless(64, 64, font.clone())?;
        let metrics = renderer.cell_metrics();
        let (width, height) = pixels(size, metrics);
        renderer.resize(width, height, metrics.dpr)?;
        Ok(Self {
            backend: GhosttyBackend::new(size, theme)?,
            renderer,
            font,
            size,
            printed: Vec::new(),
        })
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.backend.write(bytes);
    }

    pub fn resize(&mut self, size: Size) -> Result<(), EngineError> {
        let metrics = self.renderer.cell_metrics();
        let (width, height) = pixels(size, metrics);
        self.renderer.resize(width, height, metrics.dpr)?;
        self.backend.resize(size);
        self.size = size;
        Ok(())
    }

    pub fn set_focus(&mut self, focused: bool) {
        self.backend.set_focus(focused);
    }

    pub fn key_input(
        &mut self,
        key: Key,
        mods: Mods,
        action: KeyAction,
        text: Option<&str>,
    ) -> Result<bool, EngineError> {
        self.backend.key_input(key, mods, action, text)
    }

    pub fn mouse_input(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        position: (f32, f32),
    ) -> Result<bool, EngineError> {
        let metrics = self.renderer.cell_metrics();
        let (width, height) = self.renderer.viewport_px();
        let geometry = MouseGeometry {
            screen_width: width,
            screen_height: height,
            cell_width: metrics.cell_width_px.round().max(1.0) as u32,
            cell_height: metrics.cell_height_px.round().max(1.0) as u32,
        };
        self.backend
            .mouse_input(action, button, mods, position, geometry)
    }

    pub fn set_printed_commands(&mut self, printed: Vec<String>) {
        self.printed = printed;
    }

    #[must_use]
    pub fn play_lines(&self) -> Vec<PlayLineMatch> {
        play_lines::play_lines(self.backend.screen(), &self.printed)
    }

    pub fn frame(&mut self) -> Result<FrameSnapshot, EngineError> {
        self.backend.frame()
    }

    pub fn render_rgba(&mut self) -> Result<Vec<u8>, EngineError> {
        let snapshot = self.frame()?;
        Ok(self.renderer.render_to_rgba(&snapshot)?)
    }

    #[must_use]
    pub fn frame_stats(&self) -> FrameStats {
        self.renderer.last_frame_stats()
    }

    #[must_use]
    pub fn viewport_px(&self) -> (u32, u32) {
        self.renderer.viewport_px()
    }

    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub fn serialize(&self) -> SerializedScreen {
        self.backend.serialize()
    }

    pub fn drain_events(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.drain_events()
    }

    #[must_use]
    pub fn backend(&self) -> &GhosttyBackend {
        &self.backend
    }

    pub(crate) fn backend_mut(&mut self) -> &mut GhosttyBackend {
        &mut self.backend
    }

    pub(crate) fn font(&self) -> &FontConfig {
        &self.font
    }
}
