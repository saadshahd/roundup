use std::collections::BTreeMap;

use ghostty_vt::{Key, KeyAction, Mods, MouseAction, MouseButton};
use gpu_renderer::{CellMetrics, FontConfig, FrameSnapshot, FrameStats, GpuTerminalRenderer};
use gpu_terminal_host::contract::{
    PlayLineMatch, ScrollPlace, SerializedScreen, Size, SurfaceRect, TerminalBackend, ThemePalette,
    TurnRow, ViewRows,
};
use gpu_terminal_host::crop_fit::{self, Padding};
use gpu_terminal_host::mac_keys::KeyEvent as MacKeyEvent;
use gpu_terminal_host::play_lines;
use gpu_terminal_host::turns::SelectRange;

use crate::EngineError;
use crate::backend::{GhosttyBackend, MouseGeometry};
use crate::events::TerminalEngineEvent;

const DEFAULT_PADDING_LEFT_CSS: f32 = 6.0;
const DEFAULT_PADDING_TOP_CSS: f32 = 3.0;

pub struct GpuTerminalSession {
    backend: GhosttyBackend,
    renderer: GpuTerminalRenderer,
    font: FontConfig,
    size: Size,
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
    has_surface: bool,
    padding_left_css: f32,
    padding_top_css: f32,
    last_view_rows: Option<ViewRows>,
    printed: Vec<String>,
}

fn pixels(size: Size, metrics: CellMetrics) -> (u32, u32) {
    let px = |count: u16, cell: f32| (f32::from(count.max(1)) * cell).ceil().max(1.0) as u32;
    (
        px(size.cols, metrics.cell_width_px),
        px(size.rows, metrics.cell_height_px),
    )
}

fn rect_to_physical(rect: SurfaceRect, dpr: f64) -> (u32, u32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let w = (rect.width.max(1.0) * dpr).round().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let h = (rect.height.max(1.0) * dpr).round().max(1.0) as u32;
    (w, h)
}

fn sync_backend_geometry(backend: &mut GhosttyBackend, renderer: &GpuTerminalRenderer) {
    let (width, height) = renderer.viewport_px();
    let metrics = renderer.cell_metrics();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell_width = metrics.cell_width_px.round().max(1.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cell_height = metrics.cell_height_px.round().max(1.0) as u32;
    backend.set_pixel_geometry(MouseGeometry {
        screen_width: width,
        screen_height: height,
        cell_width,
        cell_height,
    });
    let (pad_left, pad_top) = renderer.padding_px();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let left = pad_left.round().max(0.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let top = pad_top.round().max(0.0) as u32;
    backend.set_padding_px(left, top, left, top);
    backend.set_dpr(metrics.dpr);
}

impl GpuTerminalSession {
    pub fn new_headless(
        size: Size,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        let mut renderer = GpuTerminalRenderer::new_headless(64, 64, font.clone())?;
        let dpr = f64::from(font.dpr).max(1.0);
        let metrics = renderer.cell_metrics();
        let (width, height) = pixels(size, metrics);
        renderer.resize(width, height, metrics.dpr)?;
        let mut backend = GhosttyBackend::new(size, theme)?;
        sync_backend_geometry(&mut backend, &renderer);
        let rect = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: f64::from(width) / dpr,
            height: f64::from(height) / dpr,
        };
        Ok(Self {
            backend,
            renderer,
            font,
            size,
            rect,
            dpr,
            visible: true,
            has_surface: false,
            padding_left_css: DEFAULT_PADDING_LEFT_CSS,
            padding_top_css: DEFAULT_PADDING_TOP_CSS,
            last_view_rows: None,
            printed: Vec::new(),
        })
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
        let mut font = self.font.clone();
        font.dpr = safe_dpr as f32;
        let mut renderer = GpuTerminalRenderer::new_with_surface(
            instance,
            surface,
            width_px,
            height_px,
            font.clone(),
        )?;
        renderer.set_padding_px(
            (self.padding_left_css * (safe_dpr as f32)).round(),
            (self.padding_top_css * (safe_dpr as f32)).round(),
        );
        self.font = font;
        self.renderer = renderer;
        self.rect = rect;
        self.dpr = safe_dpr;
        self.visible = true;
        self.has_surface = true;
        self.backend.invalidate_bridge();
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(())
    }

    pub fn detach_surface(&mut self) -> Result<(), EngineError> {
        if !self.has_surface {
            return Ok(());
        }
        let (width, height) = self.renderer.viewport_px();
        let mut font = self.font.clone();
        font.dpr = self.dpr as f32;
        let mut renderer = GpuTerminalRenderer::new_headless(width.max(1), height.max(1), font)?;
        renderer.set_padding_px(
            (self.padding_left_css * (self.dpr as f32)).round(),
            (self.padding_top_css * (self.dpr as f32)).round(),
        );
        self.renderer = renderer;
        self.has_surface = false;
        self.backend.invalidate_bridge();
        Ok(())
    }

    fn propose_for_rect(
        &self,
        width_px: u32,
        height_px: u32,
        pad_left_px: f32,
        pad_top_px: f32,
    ) -> Option<Size> {
        let metrics = self.renderer.cell_metrics();
        let padding = Padding {
            top: f64::from(pad_top_px),
            right: f64::from(pad_left_px),
            bottom: f64::from(pad_top_px),
            left: f64::from(pad_left_px),
        };
        crop_fit::propose(
            f64::from(width_px),
            f64::from(height_px),
            f64::from(metrics.cell_width_px),
            f64::from(metrics.cell_height_px),
            0.0,
            padding,
        )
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
        let prev_dpr = self.dpr;
        let has_bounds = rect.width.is_finite()
            && rect.height.is_finite()
            && rect.width > 0.0
            && rect.height > 0.0;
        let effective_visible = visible && has_bounds;
        self.rect = rect;
        self.dpr = safe_dpr;
        self.visible = effective_visible;

        if !effective_visible {
            if !has_bounds {
                return Ok(self.size);
            }
            let dpr_changed = (prev_dpr - safe_dpr).abs() >= f64::EPSILON;
            if dpr_changed {
                let mut font = self.font.clone();
                font.dpr = safe_dpr as f32;
                self.renderer.set_font(font.clone())?;
                self.font = font;
            }
            let (width_px, height_px) = rect_to_physical(rect, safe_dpr);
            let pad_left_px = (self.padding_left_css * (safe_dpr as f32)).round();
            let pad_top_px = (self.padding_top_css * (safe_dpr as f32)).round();
            return Ok(self
                .propose_for_rect(width_px, height_px, pad_left_px, pad_top_px)
                .unwrap_or(self.size));
        }

        let (prev_w, prev_h) = self.renderer.viewport_px();
        let (width_px, height_px) = rect_to_physical(rect, safe_dpr);
        let viewport_changed = prev_w != width_px || prev_h != height_px;
        let dpr_changed = (prev_dpr - safe_dpr).abs() >= f64::EPSILON;
        let pad_left_px = (self.padding_left_css * (safe_dpr as f32)).round();
        let pad_top_px = (self.padding_top_css * (safe_dpr as f32)).round();
        self.renderer.resize(width_px, height_px, safe_dpr as f32)?;
        if !viewport_changed && !dpr_changed {
            self.renderer.reconfigure_surface();
        }
        self.renderer.set_padding_px(pad_left_px, pad_top_px);
        self.font.dpr = safe_dpr as f32;
        self.backend.invalidate_bridge();
        sync_backend_geometry(&mut self.backend, &self.renderer);

        let proposed = self
            .propose_for_rect(width_px, height_px, pad_left_px, pad_top_px)
            .unwrap_or_else(|| {
                let (cols, rows) = self.renderer.grid_size();
                Size { cols, rows }
            });
        Ok(proposed)
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.backend.write(bytes);
    }

    pub fn resize(&mut self, size: Size) -> Result<(), EngineError> {
        if !self.has_surface {
            let metrics = self.renderer.cell_metrics();
            let (width, height) = pixels(size, metrics);
            self.renderer.resize(width, height, metrics.dpr)?;
        }
        self.backend.resize(size);
        self.size = size;
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(())
    }

    pub fn set_focus(&mut self, focused: bool) {
        self.backend.set_focus(focused);
    }

    pub fn set_preedit(&mut self, text: &str) {
        self.backend.set_preedit(text);
    }

    pub fn set_theme(&mut self, theme: ThemePalette) {
        self.backend.set_theme(theme);
    }

    #[must_use]
    pub fn theme(&self) -> &ThemePalette {
        self.backend.theme()
    }

    pub fn set_font(&mut self, mut font: FontConfig) -> Result<CellMetrics, EngineError> {
        if !font.dpr.is_finite() || font.dpr <= 0.0 {
            font.dpr = self.dpr as f32;
        }
        self.backend
            .set_font(font.family.clone(), font.size_pt, font.line_height);
        self.renderer.set_font(font.clone())?;
        self.font = font;
        sync_backend_geometry(&mut self.backend, &self.renderer);
        Ok(self.renderer.cell_metrics())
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
    pub fn scroll_place(&self) -> Option<ScrollPlace> {
        self.backend.scroll_place()
    }

    pub fn restore_scroll(&mut self, place: &ScrollPlace) -> Vec<TerminalEngineEvent> {
        self.backend.restore_scroll(place);
        self.backend.drain_events()
    }

    pub fn find(&mut self, query: &str, backwards: bool) -> bool {
        self.backend.find(query, backwards)
    }

    #[must_use]
    pub fn selection(&self) -> String {
        self.backend.selection()
    }

    pub fn begin_selection(
        &mut self,
        x_px: f32,
        y_px: f32,
        click_count: isize,
    ) -> Vec<TerminalEngineEvent> {
        self.backend.begin_selection(x_px, y_px, click_count);
        self.backend.drain_events()
    }

    pub fn extend_selection(&mut self, x_px: f32, y_px: f32) -> Vec<TerminalEngineEvent> {
        self.backend.extend_selection(x_px, y_px);
        self.backend.drain_events()
    }

    pub fn end_selection(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.end_selection();
        self.backend.drain_events()
    }

    #[must_use]
    pub fn turns(&self) -> Vec<TurnRow> {
        self.backend.turns()
    }

    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        self.backend.select_turn(index, extend)
    }

    pub fn reset(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.reset();
        self.backend.invalidate_bridge();
        self.backend.drain_events()
    }

    pub fn set_pictures(&mut self, pictures: Option<&BTreeMap<String, String>>) {
        self.backend.set_pictures(pictures);
    }

    #[must_use]
    pub fn resolve_picture_path(&self, id: &str) -> Option<&str> {
        self.backend.resolve_picture_path(id)
    }

    pub fn paste(&mut self, text: &str) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        let _ = self.backend.paste(text)?;
        Ok(self.backend.drain_events())
    }

    pub fn handle_mac_key(&mut self, event: MacKeyEvent) -> Vec<TerminalEngineEvent> {
        let _ = self.backend.editing_key(event);
        self.backend.drain_events()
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

    pub fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
        click_count: isize,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.backend
            .handle_mouse_event(action, button, mods, x_px, y_px, click_count)
    }

    pub fn clear_hover(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.clear_hover()
    }

    pub fn reset_pointer(&mut self) -> Vec<TerminalEngineEvent> {
        self.backend.reset_pointer()
    }

    #[must_use]
    pub fn is_mouse_tracking(&self) -> bool {
        self.backend.is_mouse_tracking()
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

    pub fn render_frame_pipelined(
        &mut self,
    ) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
        if self.has_surface && !self.visible {
            let events = self.backend.drain_events();
            return Ok((self.renderer.last_frame_stats(), events));
        }
        let snapshot = self.backend.frame()?;
        if self.has_surface && self.visible {
            self.renderer.render_to_surface(&snapshot)?;
            if self.renderer.last_present_skipped() {
                self.backend.invalidate_bridge();
                return Ok((self.renderer.last_frame_stats(), Vec::new()));
            }
        } else {
            self.renderer.render_to_offscreen_async(&snapshot)?;
        }
        let stats = self.renderer.last_frame_stats();
        let mut events = self.backend.drain_events();
        let rows = self.view_rows();
        if self.last_view_rows != Some(rows) {
            self.last_view_rows = Some(rows);
            events.push(TerminalEngineEvent::Rows(rows));
        }
        events.push(TerminalEngineEvent::Frame);
        Ok((stats, events))
    }

    #[must_use]
    pub fn cell_metrics(&self) -> CellMetrics {
        self.renderer.cell_metrics()
    }

    #[must_use]
    pub fn cursor_rect_css(&self) -> (f64, f64, f64, f64) {
        let metrics = self.renderer.cell_metrics();
        let dpr = self.dpr.max(1.0);
        let cell_w = f64::from(metrics.cell_width_px) / dpr;
        let cell_h = f64::from(metrics.cell_height_px) / dpr;
        let screen = self.backend.screen();
        let (cursor_abs_row, cursor_col) = screen.cursor();
        let viewport_y = screen.viewport_y();
        let view_row = cursor_abs_row.saturating_sub(viewport_y);
        let x = f64::from(self.padding_left_css) + (cursor_col as f64) * cell_w;
        let y = f64::from(self.padding_top_css) + (view_row as f64) * cell_h;
        (x, y, cell_w.max(1.0), cell_h.max(1.0))
    }

    #[must_use]
    pub fn view_rows(&self) -> ViewRows {
        let metrics = self.renderer.cell_metrics();
        let height = f64::from(metrics.cell_height_px) / self.dpr.max(1.0);
        let screen = self.backend.screen();
        let count = screen.rows();
        let base_y = screen.base_y();
        let viewport_y = screen.viewport_y();
        let (cursor_abs_row, _) = screen.cursor();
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

    #[must_use]
    pub fn font(&self) -> &FontConfig {
        &self.font
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rgba;
    use gpu_renderer::RenderError;

    fn test_theme() -> ThemePalette {
        let color = |v: u8| Rgba {
            r: v,
            g: v,
            b: v,
            a: 255,
        };
        ThemePalette {
            fg: color(220),
            bg: color(20),
            cursor: color(200),
            selection_bg: color(80),
            selection_fg: None,
            ansi: [color(100); 16],
        }
    }

    #[test]
    fn gt3_attached_resize_preserves_viewport_and_hidden_skips_offscreen_render()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = match GpuTerminalSession::new_headless(
            Size { cols: 80, rows: 24 },
            FontConfig::default(),
            test_theme(),
        ) {
            Ok(session) => session,
            Err(EngineError::Render(RenderError::AdapterUnavailable(_))) => return Ok(()),
            Err(error) => return Err(Box::new(error)),
        };

        let live = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 900.0,
            height: 600.0,
        };
        session.set_rect(live, 2.0, true)?;
        let expected_viewport = session.viewport_px();
        assert_eq!(expected_viewport, (1800, 1200));

        session.has_surface = true;
        session.resize(Size { cols: 40, rows: 12 })?;
        assert_eq!(session.size(), Size { cols: 40, rows: 12 });
        assert_eq!(session.viewport_px(), expected_viewport);

        session.set_rect(live, 2.0, false)?;
        session.write(b"while hidden\r\n");
        let (hidden_stats, hidden_events) = session.render_frame_pipelined()?;
        assert_eq!(hidden_stats.rows_shaped, 0);
        assert!(
            !hidden_events
                .iter()
                .any(|event| matches!(event, TerminalEngineEvent::Rows(_)))
        );

        session.has_surface = false;
        session.set_rect(live, 2.0, true)?;
        let (shown_stats, shown_events) = session.render_frame_pipelined()?;
        assert!(shown_stats.rows_shaped > 0);
        assert!(
            shown_events
                .iter()
                .any(|event| matches!(event, TerminalEngineEvent::Frame))
        );
        Ok(())
    }

    #[test]
    fn gt3_hidden_non_empty_set_rect_proposes_fit_without_rendering()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut session = match GpuTerminalSession::new_headless(
            Size { cols: 80, rows: 24 },
            FontConfig::default(),
            test_theme(),
        ) {
            Ok(session) => session,
            Err(EngineError::Render(RenderError::AdapterUnavailable(_))) => return Ok(()),
            Err(error) => return Err(Box::new(error)),
        };

        let live = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 1200.0,
            height: 800.0,
        };
        let zero = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };

        session.has_surface = true;
        let hidden_fitted = session.set_rect(live, 2.0, false)?;
        assert_ne!(hidden_fitted, Size { cols: 80, rows: 24 });

        session.write(b"hidden snapshot\r\n");
        let (hidden_stats, _) = session.render_frame_pipelined()?;
        assert_eq!(hidden_stats.rows_shaped, 0);

        let zero_fitted = session.set_rect(zero, 2.0, false)?;
        assert_eq!(zero_fitted, Size { cols: 80, rows: 24 });

        let visible_fitted = session.set_rect(live, 2.0, true)?;
        assert_eq!(hidden_fitted, visible_fitted);
        Ok(())
    }
}
