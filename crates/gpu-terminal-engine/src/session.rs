use std::collections::BTreeMap;

use ghostty_vt::{Key, KeyAction, Mods, MouseAction, MouseButton};
use gpu_renderer::{CellMetrics, FontConfig, FrameStats, GpuTerminalRenderer};
use gpu_terminal_host::contract::{
    PlayLineMatch, PrintedLink, Screen, ScrollPlace, ScrollRange, SerializedScreen, Size,
    SurfaceRect, TerminalBackend, ThemePalette, TurnRow, ViewRows,
};
use gpu_terminal_host::crop_fit::{self, Padding};
use gpu_terminal_host::mac_keys::KeyEvent as MacKeyEvent;
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::turns::SelectRange;

use crate::EngineError;
use crate::backend::GhosttyBackend;
use crate::events::{ClipboardWriteEvent, ProgramStatusEvent, TerminalEngineEvent};
use crate::frame_bridge::FrameBridge;
use crate::turns_ux::SemanticTurn;
use crate::turns_ux::view::{StickyTurnHeader, TurnMinimap};

const DEFAULT_PADDING_LEFT_CSS: f32 = 6.0;
const DEFAULT_PADDING_TOP_CSS: f32 = 3.0;

pub struct GpuTerminalSession {
    backend: GhosttyBackend,
    bridge: FrameBridge,
    renderer: GpuTerminalRenderer,
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
    has_surface: bool,
    padding_left_css: f32,
    padding_top_css: f32,
    last_view_rows: Option<ViewRows>,
}

impl GpuTerminalSession {
    pub fn new_headless(
        cols: u16,
        rows: u16,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        let mut renderer = GpuTerminalRenderer::new_headless(64, 64, font.clone())?;
        let dpr = f64::from(font.dpr);
        let pad_left_px = (DEFAULT_PADDING_LEFT_CSS * font.dpr).round();
        let pad_top_px = (DEFAULT_PADDING_TOP_CSS * font.dpr).round();
        renderer.set_padding_px(pad_left_px, pad_top_px);

        let metrics = renderer.cell_metrics();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width_px = (f32::from(cols.max(2)) * metrics.cell_width_px + pad_left_px * 2.0)
            .ceil()
            .max(1.0) as u32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height_px = (f32::from(rows.max(1)) * metrics.cell_height_px + pad_top_px * 2.0)
            .ceil()
            .max(1.0) as u32;
        renderer.resize(width_px, height_px, metrics.dpr)?;

        let mut backend = GhosttyBackend::new(cols, rows)?;
        backend.set_theme(theme);
        backend.set_font(font.family, font.size_pt, font.line_height);
        sync_backend_geometry(&mut backend, &renderer);

        let bridge = FrameBridge::new()?;
        let rect = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: f64::from(width_px) / dpr.max(1.0),
            height: f64::from(height_px) / dpr.max(1.0),
        };

        Ok(Self {
            backend,
            bridge,
            renderer,
            rect,
            dpr,
            visible: true,
            has_surface: false,
            padding_left_css: DEFAULT_PADDING_LEFT_CSS,
            padding_top_css: DEFAULT_PADDING_TOP_CSS,
            last_view_rows: None,
        })
    }

    pub fn new_headless_with_size(
        cols: u16,
        rows: u16,
        width_px: u32,
        height_px: u32,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        let mut renderer =
            GpuTerminalRenderer::new_headless(width_px.max(1), height_px.max(1), font.clone())?;
        let dpr = f64::from(font.dpr);
        renderer.set_padding_px(
            (DEFAULT_PADDING_LEFT_CSS * font.dpr).round(),
            (DEFAULT_PADDING_TOP_CSS * font.dpr).round(),
        );

        let mut backend = GhosttyBackend::new(cols, rows)?;
        backend.set_theme(theme);
        backend.set_font(font.family, font.size_pt, font.line_height);
        sync_backend_geometry(&mut backend, &renderer);

        let bridge = FrameBridge::new()?;
        let rect = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: f64::from(width_px.max(1)) / dpr.max(1.0),
            height: f64::from(height_px.max(1)) / dpr.max(1.0),
        };

        Ok(Self {
            backend,
            bridge,
            renderer,
            rect,
            dpr,
            visible: true,
            has_surface: false,
            padding_left_css: DEFAULT_PADDING_LEFT_CSS,
            padding_top_css: DEFAULT_PADDING_TOP_CSS,
            last_view_rows: None,
        })
    }

    pub fn attach_surface(
        &mut self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        rect: SurfaceRect,
        dpr: f64,
    ) -> Result<(), EngineError> {
        let safe_dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            1.0
        };
        let (width_px, height_px) = rect_to_physical(rect, safe_dpr);
        let mut font = self.backend.font().clone();
        font.dpr = safe_dpr as f32;

        let mut renderer = GpuTerminalRenderer::new_for_surface(target, width_px, height_px, font)?;
        renderer.set_padding_px(
            (self.padding_left_css * (safe_dpr as f32)).round(),
            (self.padding_top_css * (safe_dpr as f32)).round(),
        );
        self.renderer = renderer;
        self.rect = rect;
        self.dpr = safe_dpr;
        self.visible = true;
        self.has_surface = true;
        self.bridge.invalidate();
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(())
    }

    pub fn attach_raw_surface(
        &mut self,
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        rect: SurfaceRect,
        dpr: f64,
    ) -> Result<(), EngineError> {
        let safe_dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            1.0
        };
        let (width_px, height_px) = rect_to_physical(rect, safe_dpr);
        let mut font = self.backend.font().clone();
        font.dpr = safe_dpr as f32;

        let mut renderer =
            GpuTerminalRenderer::new_with_surface(instance, surface, width_px, height_px, font)?;
        renderer.set_padding_px(
            (self.padding_left_css * (safe_dpr as f32)).round(),
            (self.padding_top_css * (safe_dpr as f32)).round(),
        );
        self.renderer = renderer;
        self.rect = rect;
        self.dpr = safe_dpr;
        self.visible = true;
        self.has_surface = true;
        self.bridge.invalidate();
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(())
    }

    pub fn detach_surface(&mut self) -> Result<(), EngineError> {
        if !self.has_surface {
            return Ok(());
        }
        let (w, h) = self.renderer.viewport_px();
        let mut font = self.backend.font().clone();
        font.dpr = self.dpr as f32;
        let mut renderer = GpuTerminalRenderer::new_headless(w.max(1), h.max(1), font)?;
        renderer.set_padding_px(
            (self.padding_left_css * (self.dpr as f32)).round(),
            (self.padding_top_css * (self.dpr as f32)).round(),
        );
        self.renderer = renderer;
        self.has_surface = false;
        self.bridge.invalidate();
        Ok(())
    }

    pub fn set_padding_css(&mut self, left_css: f32, top_css: f32) {
        self.padding_left_css = if left_css.is_finite() {
            left_css.max(0.0)
        } else {
            0.0
        };
        self.padding_top_css = if top_css.is_finite() {
            top_css.max(0.0)
        } else {
            0.0
        };
        let dpr = self.dpr as f32;
        self.renderer.set_padding_px(
            (self.padding_left_css * dpr).round(),
            (self.padding_top_css * dpr).round(),
        );
        sync_backend_geometry(&mut self.backend, &self.renderer);
    }

    pub fn write(&mut self, bytes: &[u8]) -> Vec<TerminalEngineEvent> {
        self.backend.write_and_collect(bytes)
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), EngineError> {
        self.backend.resize_grid(cols, rows)
    }

    pub fn set_rect(
        &mut self,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
    ) -> Result<Size, EngineError> {
        let safe_dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            self.dpr
        };
        self.rect = rect;
        self.dpr = safe_dpr;
        self.visible = visible;

        if !visible
            || !rect.width.is_finite()
            || !rect.height.is_finite()
            || rect.width <= 0.0
            || rect.height <= 0.0
        {
            return Ok(Size {
                cols: u16::try_from(self.backend.cols()).unwrap_or(2),
                rows: u16::try_from(self.backend.rows()).unwrap_or(1),
            });
        }

        let (width_px, height_px) = rect_to_physical(rect, safe_dpr);
        let pad_left_px = (self.padding_left_css * (safe_dpr as f32)).round();
        let pad_top_px = (self.padding_top_css * (safe_dpr as f32)).round();
        self.renderer.resize(width_px, height_px, safe_dpr as f32)?;
        self.renderer.set_padding_px(pad_left_px, pad_top_px);
        sync_backend_geometry(&mut self.backend, &self.renderer);

        let metrics = self.renderer.cell_metrics();
        let padding = Padding {
            top: f64::from(pad_top_px),
            right: f64::from(pad_left_px),
            bottom: f64::from(pad_top_px),
            left: f64::from(pad_left_px),
        };
        let proposed = crop_fit::propose(
            f64::from(width_px),
            f64::from(height_px),
            f64::from(metrics.cell_width_px),
            f64::from(metrics.cell_height_px),
            0.0,
            padding,
        )
        .unwrap_or_else(|| {
            let (c, r) = self.renderer.grid_size();
            Size { cols: c, rows: r }
        });
        Ok(proposed)
    }

    pub fn set_theme(&mut self, theme: ThemePalette) {
        self.backend.set_theme(theme);
    }

    pub fn set_font(&mut self, mut font: FontConfig) -> Result<CellMetrics, EngineError> {
        if !font.dpr.is_finite() || font.dpr <= 0.0 {
            font.dpr = self.dpr as f32;
        }
        self.backend
            .set_font(font.family.clone(), font.size_pt, font.line_height);
        self.renderer.set_font(font)?;
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(self.renderer.cell_metrics())
    }

    pub fn set_focus(&mut self, focused: bool) -> Vec<TerminalEngineEvent> {
        self.backend.set_focus(focused);
        self.backend.drain_events()
    }

    pub fn scroll(&mut self, delta_lines: i32) -> Vec<TerminalEngineEvent> {
        self.backend.scroll(delta_lines);
        self.backend.drain_events()
    }

    pub fn scroll_to_bottom(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.scroll_to_bottom();
        self.backend.drain_events()
    }

    #[must_use]
    pub fn is_at_bottom(&self) -> bool {
        self.backend.is_at_bottom()
    }

    #[must_use]
    pub fn is_mouse_tracking(&self) -> bool {
        self.backend.is_mouse_tracking()
    }

    pub fn reset(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.reset();
        self.bridge.invalidate();
        self.backend.drain_events()
    }

    pub fn set_pictures(&mut self, pictures: Option<&BTreeMap<String, String>>) {
        self.backend.set_pictures(pictures);
    }

    #[must_use]
    pub fn cursor_rect_css(&self) -> (f64, f64, f64, f64) {
        let metrics = self.renderer.cell_metrics();
        let dpr = self.dpr.max(1.0);
        let cell_w = f64::from(metrics.cell_width_px) / dpr;
        let cell_h = f64::from(metrics.cell_height_px) / dpr;
        let (cursor_abs_row, cursor_col) = self.backend.cursor();
        let viewport_y = self.backend.viewport_y();
        let view_row = cursor_abs_row.saturating_sub(viewport_y);
        let x = f64::from(self.padding_left_css) + (cursor_col as f64) * cell_w;
        let y = f64::from(self.padding_top_css) + (view_row as f64) * cell_h;
        (x, y, cell_w.max(1.0), cell_h.max(1.0))
    }

    #[must_use]
    pub fn scroll_place(&self) -> Option<ScrollPlace> {
        self.backend.scroll_place()
    }

    pub fn restore_scroll(&mut self, place: &ScrollPlace) -> Vec<TerminalEngineEvent> {
        self.backend.restore_scroll(place)
    }

    #[must_use]
    pub fn scroll_range(&self) -> ScrollRange {
        self.backend.scroll_range()
    }

    pub fn find(&mut self, query: &str, backwards: bool) -> bool {
        self.backend.find(query, backwards)
    }

    #[must_use]
    pub fn selection(&self) -> String {
        self.backend.selection()
    }

    #[must_use]
    pub fn serialize(&self) -> SerializedScreen {
        self.backend.serialize()
    }

    #[must_use]
    pub fn turns(&self) -> Vec<TurnRow> {
        self.backend.turns()
    }

    #[must_use]
    pub fn semantic_turns(&self) -> Vec<SemanticTurn> {
        self.backend.semantic_turns()
    }

    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
        self.backend.toggle_turn_fold(turn_index)
    }

    pub fn set_turn_folded(&mut self, turn_index: usize, folded: bool) {
        self.backend.set_turn_folded(turn_index, folded);
    }

    #[must_use]
    pub fn folded_turns(&self) -> Vec<usize> {
        self.backend.folded_turns()
    }

    #[must_use]
    pub fn sticky_turn_header(&self) -> Option<StickyTurnHeader> {
        self.backend.sticky_turn_header()
    }

    #[must_use]
    pub fn copy_turn_output(&self, turn_index: usize) -> Option<String> {
        self.backend.copy_turn_output(turn_index)
    }

    #[must_use]
    pub fn turn_minimap(&self) -> TurnMinimap {
        self.backend.turn_minimap()
    }

    pub fn jump_to_turn(&mut self, turn_index: usize) -> bool {
        self.backend.jump_to_turn(turn_index)
    }

    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        self.backend.select_turn(index, extend)
    }

    #[must_use]
    pub fn play_lines(&self, printed: &[String]) -> Vec<PlayLineMatch> {
        self.backend.play_lines(printed)
    }

    #[must_use]
    pub fn link_at(&self, col: usize, row: usize) -> Option<PrintedLink> {
        self.backend.link_at(col, row)
    }

    pub fn handle_key_event(
        &mut self,
        action: KeyAction,
        key: Key,
        mods: Mods,
        text: Option<&str>,
        unshifted_codepoint: Option<u32>,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.backend
            .handle_key_event(action, key, mods, text, unshifted_codepoint)
    }

    pub fn handle_mac_key(&mut self, event: MacKeyEvent) -> Vec<TerminalEngineEvent> {
        self.backend.handle_mac_key(event)
    }

    pub fn send_user_input(&mut self, bytes: Vec<u8>) -> Vec<TerminalEngineEvent> {
        self.backend.send_user_input(bytes)
    }

    pub fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.backend
            .handle_mouse_event(action, button, mods, x_px, y_px)
    }

    pub fn begin_selection(
        &mut self,
        x_px: f32,
        y_px: f32,
        click_count: isize,
    ) -> Vec<TerminalEngineEvent> {
        let (pad_x, pad_y) = self.renderer.padding_px();
        self.backend.begin_selection(
            (x_px - pad_x).max(0.0),
            (y_px - pad_y).max(0.0),
            click_count,
        )
    }

    pub fn extend_selection(&mut self, x_px: f32, y_px: f32) -> Vec<TerminalEngineEvent> {
        let (pad_x, pad_y) = self.renderer.padding_px();
        self.backend
            .extend_selection((x_px - pad_x).max(0.0), (y_px - pad_y).max(0.0))
    }

    pub fn end_selection(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.end_selection()
    }

    pub fn paste(&mut self, text: &str) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.backend.paste(text)
    }

    pub fn render_frame(&mut self) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
        let metrics = self.renderer.cell_metrics();
        let snapshot = self.bridge.sync(&mut self.backend, metrics)?;

        if self.has_surface && self.visible {
            self.renderer.render_to_surface(snapshot)?;
        } else {
            self.renderer.render_to_offscreen(snapshot)?;
        }

        let stats = self.renderer.last_frame_stats();
        let events = self.collect_frame_events();
        Ok((stats, events))
    }

    pub fn render_frame_pipelined(
        &mut self,
    ) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
        let metrics = self.renderer.cell_metrics();
        let snapshot = self.bridge.sync(&mut self.backend, metrics)?;

        if self.has_surface && self.visible {
            self.renderer.render_to_surface(snapshot)?;
        } else {
            self.renderer.render_to_offscreen_async(snapshot)?;
        }

        let stats = self.renderer.last_frame_stats();
        let events = self.collect_frame_events();
        Ok((stats, events))
    }

    pub fn wait_gpu_idle(&self) -> Result<(), EngineError> {
        self.renderer.wait_idle()?;
        Ok(())
    }

    pub fn render_frame_rgba(
        &mut self,
    ) -> Result<(Vec<u8>, FrameStats, Vec<TerminalEngineEvent>), EngineError> {
        let metrics = self.renderer.cell_metrics();
        let snapshot = self.bridge.sync(&mut self.backend, metrics)?;
        let rgba = self.renderer.render_to_rgba(snapshot)?;
        let stats = self.renderer.last_frame_stats();
        let events = self.collect_frame_events();
        Ok((rgba, stats, events))
    }

    #[must_use]
    pub fn last_frame_snapshot(&self) -> &gpu_renderer::FrameSnapshot {
        self.bridge.snapshot()
    }

    #[must_use]
    pub fn view_rows(&self) -> ViewRows {
        let metrics = self.renderer.cell_metrics();
        let height = f64::from(metrics.cell_height_px) / self.dpr.max(1.0);
        let count = self.backend.rows();
        let base_y = self.backend.base_y();
        let viewport_y = self.backend.viewport_y();
        let (cursor_abs_row, _) = self.backend.cursor();
        let cursor = if cursor_abs_row >= viewport_y
            && cursor_abs_row < viewport_y.saturating_add(count)
            && viewport_y == base_y
        {
            Some(cursor_abs_row.saturating_sub(viewport_y))
        } else {
            None
        };
        ViewRows {
            height,
            count,
            cursor,
        }
    }

    #[must_use]
    pub fn cell_metrics(&self) -> CellMetrics {
        self.renderer.cell_metrics()
    }

    #[must_use]
    pub fn viewport_px(&self) -> (u32, u32) {
        self.renderer.viewport_px()
    }

    #[must_use]
    pub fn rect(&self) -> SurfaceRect {
        self.rect
    }

    #[must_use]
    pub fn has_surface(&self) -> bool {
        self.has_surface
    }

    #[must_use]
    pub fn backend(&self) -> &GhosttyBackend {
        &self.backend
    }

    #[must_use]
    pub fn backend_mut(&mut self) -> &mut GhosttyBackend {
        &mut self.backend
    }

    #[must_use]
    pub fn title(&self) -> &str {
        self.backend.title()
    }

    #[must_use]
    pub fn pwd(&self) -> &str {
        self.backend.pwd()
    }

    #[must_use]
    pub fn program_status(&self) -> Option<&ProgramStatusEvent> {
        self.backend.program_status()
    }

    #[must_use]
    pub fn last_clipboard_write(&self) -> Option<&ClipboardWriteEvent> {
        self.backend.last_clipboard_write()
    }

    #[must_use]
    pub fn resolve_picture_path(&self, id: &str) -> Option<&str> {
        self.backend.resolve_picture_path(id)
    }

    #[must_use]
    pub fn pictures(&self) -> &Pictures {
        self.backend.pictures()
    }

    fn collect_frame_events(&mut self) -> Vec<TerminalEngineEvent> {
        let mut events = self.backend.drain_events();
        let rows = self.view_rows();
        if self.last_view_rows != Some(rows) {
            self.last_view_rows = Some(rows);
            events.push(TerminalEngineEvent::Rows(rows));
        }
        events.push(TerminalEngineEvent::Frame);
        events
    }
}

fn rect_to_physical(rect: SurfaceRect, dpr: f64) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let w = (rect.width.max(1.0) * dpr).round().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let h = (rect.height.max(1.0) * dpr).round().max(1.0) as u32;
    (w, h)
}

fn sync_backend_geometry(backend: &mut GhosttyBackend, renderer: &GpuTerminalRenderer) {
    let (w, h) = renderer.viewport_px();
    let metrics = renderer.cell_metrics();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell_w = metrics.cell_width_px.round().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell_h = metrics.cell_height_px.round().max(1.0) as u32;
    backend.set_pixel_geometry(w, h, cell_w, cell_h);
    let (pad_left, pad_top) = renderer.padding_px();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pad_x = pad_left.round().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let pad_y = pad_top.round().max(0.0) as u32;
    backend.set_padding_px(pad_x, pad_y, pad_x, pad_y);
    if let (Ok(cols), Ok(rows)) = (backend.terminal().cols(), backend.terminal().rows()) {
        let _ = backend.resize_grid(cols, rows);
    }
}
