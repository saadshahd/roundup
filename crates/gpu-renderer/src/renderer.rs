use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::atlas::{GlyphAtlas, GlyphInstance};
use crate::box_drawing::RectInstance;
use crate::error::RenderError;
use crate::kitty::KittyManager;
use crate::pipeline::{GpuPipelines, OffscreenTarget, is_srgb_format};
use crate::row_paint::{emit_cursor_rect, emit_turn_gutter_marks};
use crate::shaper::{CachedRow, RowShaper};
use crate::types::{
    CellMetrics, CursorStyle, FontConfig, FrameSnapshot, FrameStats, Rgba, ThemePalette,
};

struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    alpha_modes: Vec<wgpu::CompositeAlphaMode>,
}

pub struct GpuTerminalRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    device_lost: Arc<AtomicBool>,
    surface_lost: bool,
    surface: Option<SurfaceState>,
    offscreen: Option<OffscreenTarget>,
    offscreen_pipelines: Option<GpuPipelines>,
    pipelines: GpuPipelines,
    atlas: GlyphAtlas,
    kitty: KittyManager,
    shaper: RowShaper,
    width_px: u32,
    height_px: u32,
    padding_px: [f32; 2],
    row_cache: Vec<CachedRow>,
    next_row_cache: Vec<CachedRow>,
    cached_theme: Option<ThemePalette>,
    cached_cols: u16,
    cached_atlas_gen: u64,
    cache_invalidated: bool,
    surface_needs_reconfigure: bool,
    drawables_released: bool,
    last_present_skipped: bool,
    staging_bg: Vec<RectInstance>,
    staging_block_cursor: Vec<RectInstance>,
    staging_fg_rects: Vec<RectInstance>,
    staging_glyphs: Vec<GlyphInstance>,
    staging_cursor_rects: Vec<RectInstance>,
    last_stats: FrameStats,
}

impl GpuTerminalRenderer {
    pub fn new_headless(
        width_px: u32,
        height_px: u32,
        font: FontConfig,
    ) -> Result<Self, RenderError> {
        validate_dimensions(width_px, height_px, font.dpr)?;
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .or_else(|_| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
                apply_limit_buckets: false,
            }))
        })
        .map_err(|e| RenderError::AdapterUnavailable(e.to_string()))?;

        let (device, queue) = request_device(&adapter)?;
        let device_lost = watch_loss(&device);
        let shaper = RowShaper::new(font)?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let (pipelines, atlas_bgl, kitty_bgl) = GpuPipelines::new(&device, format);
        let atlas = GlyphAtlas::new(&device, atlas_bgl);
        let kitty = KittyManager::new(&device, kitty_bgl);
        let offscreen = OffscreenTarget::new(&device, width_px, height_px);

        Ok(Self {
            device,
            queue,
            device_lost,
            surface_lost: false,
            surface: None,
            offscreen: Some(offscreen),
            offscreen_pipelines: None,
            pipelines,
            atlas,
            kitty,
            shaper,
            width_px,
            height_px,
            padding_px: [0.0, 0.0],
            row_cache: Vec::new(),
            next_row_cache: Vec::new(),
            cached_theme: None,
            cached_cols: 0,
            cached_atlas_gen: 0,
            cache_invalidated: true,
            surface_needs_reconfigure: false,
            drawables_released: false,
            last_present_skipped: false,
            staging_bg: Vec::with_capacity(256),
            staging_block_cursor: Vec::with_capacity(2),
            staging_fg_rects: Vec::with_capacity(256),
            staging_glyphs: Vec::with_capacity(4096),
            staging_cursor_rects: Vec::with_capacity(2),
            last_stats: FrameStats::default(),
        })
    }

    pub fn new_with_surface(
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        width_px: u32,
        height_px: u32,
        font: FontConfig,
    ) -> Result<Self, RenderError> {
        validate_dimensions(width_px, height_px, font.dpr)?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| RenderError::AdapterUnavailable(e.to_string()))?;

        let (device, queue) = request_device(&adapter)?;
        let device_lost = watch_loss(&device);
        let caps = surface.get_capabilities(&adapter);
        let format = pick_surface_format(&caps.formats)?;
        let alpha_mode = pick_alpha_mode(&caps.alpha_modes);
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes
                .first()
                .copied()
                .unwrap_or(wgpu::PresentMode::Fifo)
        };

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width_px,
            height: height_px,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let shaper = RowShaper::new(font)?;
        let (pipelines, atlas_bgl, kitty_bgl) = GpuPipelines::new(&device, format);
        let atlas = GlyphAtlas::new(&device, atlas_bgl);
        let kitty = KittyManager::new(&device, kitty_bgl);

        Ok(Self {
            device,
            queue,
            device_lost,
            surface_lost: false,
            surface: Some(SurfaceState {
                surface,
                config,
                alpha_modes: caps.alpha_modes,
            }),
            offscreen: None,
            offscreen_pipelines: None,
            pipelines,
            atlas,
            kitty,
            shaper,
            width_px,
            height_px,
            padding_px: [0.0, 0.0],
            row_cache: Vec::new(),
            next_row_cache: Vec::new(),
            cached_theme: None,
            cached_cols: 0,
            cached_atlas_gen: 0,
            cache_invalidated: true,
            surface_needs_reconfigure: false,
            drawables_released: false,
            last_present_skipped: false,
            staging_bg: Vec::with_capacity(256),
            staging_block_cursor: Vec::with_capacity(2),
            staging_fg_rects: Vec::with_capacity(256),
            staging_glyphs: Vec::with_capacity(4096),
            staging_cursor_rects: Vec::with_capacity(2),
            last_stats: FrameStats::default(),
        })
    }

    #[cfg(debug_assertions)]
    pub fn force_device_loss(&mut self) {
        self.device.destroy();
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    #[cfg(debug_assertions)]
    pub fn force_surface_loss(&mut self) {
        self.surface_lost = true;
    }

    fn check_lost(&self) -> Result<(), RenderError> {
        if self.surface_lost || self.device_lost.load(Ordering::Acquire) {
            return Err(RenderError::Lost);
        }
        Ok(())
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32, dpr: f32) -> Result<(), RenderError> {
        validate_dimensions(width_px, height_px, dpr)?;
        let dpr_changed = (self.shaper.font_config().dpr - dpr).abs() >= f32::EPSILON;
        if dpr_changed {
            self.shaper.set_dpr(dpr)?;
            self.cache_invalidated = true;
        }

        let size_changed = self.width_px != width_px || self.height_px != height_px;
        if size_changed {
            self.width_px = width_px;
            self.height_px = height_px;
            if self.offscreen.is_some() {
                self.offscreen = Some(OffscreenTarget::new(&self.device, width_px, height_px));
            }
        }
        if size_changed || dpr_changed || self.surface_needs_reconfigure {
            self.drawables_released = false;
            if let Some(surface_state) = &mut self.surface {
                surface_state.config.width = width_px;
                surface_state.config.height = height_px;
                surface_state
                    .surface
                    .configure(&self.device, &surface_state.config);
            }
            self.surface_needs_reconfigure = false;
        }
        Ok(())
    }

    pub fn release_drawables(&mut self) {
        self.offscreen = None;
        if self.drawables_released {
            return;
        }
        self.drawables_released = true;
        if let Some(surface_state) = &mut self.surface {
            surface_state.config.width = 1;
            surface_state.config.height = 1;
            surface_state
                .surface
                .configure(&self.device, &surface_state.config);
            for _ in 0..=surface_state.config.desired_maximum_frame_latency {
                match surface_state.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(tex)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => self.queue.present(tex),
                    _ => break,
                }
            }
        }
    }

    #[must_use]
    pub fn live_target_px(&self) -> u64 {
        let offscreen = self.offscreen.as_ref().map_or(0, |target| {
            let (w, h) = target.dimensions();
            u64::from(w) * u64::from(h)
        });
        let surface = self.surface.as_ref().map_or(0, |state| {
            u64::from(state.config.width) * u64::from(state.config.height)
        });
        offscreen + surface
    }

    pub fn reconfigure_surface(&mut self) {
        self.drawables_released = false;
        self.cache_invalidated = true;
        self.surface_needs_reconfigure = false;
        if let Some(surface_state) = &mut self.surface {
            surface_state.config.width = self.width_px;
            surface_state.config.height = self.height_px;
            surface_state
                .surface
                .configure(&self.device, &surface_state.config);
        }
    }

    #[must_use]
    pub fn last_present_skipped(&self) -> bool {
        self.last_present_skipped
    }

    pub fn set_font(&mut self, font: FontConfig) -> Result<(), RenderError> {
        self.shaper.set_font(font)?;
        self.cache_invalidated = true;
        Ok(())
    }

    #[must_use]
    pub fn missing_families(&self) -> &[String] {
        self.shaper.missing_families()
    }

    #[must_use]
    pub fn cell_metrics(&self) -> CellMetrics {
        self.shaper.metrics()
    }

    #[must_use]
    pub fn viewport_px(&self) -> (u32, u32) {
        (self.width_px, self.height_px)
    }

    pub fn set_padding_px(&mut self, left_px: f32, top_px: f32) {
        let left = if left_px.is_finite() {
            left_px.max(0.0)
        } else {
            0.0
        };
        let top = if top_px.is_finite() {
            top_px.max(0.0)
        } else {
            0.0
        };
        self.padding_px = [left, top];
    }

    #[must_use]
    pub fn padding_px(&self) -> (f32, f32) {
        (self.padding_px[0], self.padding_px[1])
    }

    #[must_use]
    pub fn grid_size(&self) -> (u16, u16) {
        let m = self.shaper.metrics();
        let avail_w = (self.width_px as f32 - self.padding_px[0]).max(0.0);
        let avail_h = (self.height_px as f32 - self.padding_px[1]).max(0.0);
        let cols_f = (avail_w / m.cell_width_px.max(1.0)).floor();
        let rows_f = (avail_h / m.cell_height_px.max(1.0)).floor();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let cols = cols_f.clamp(1.0, f32::from(u16::MAX)) as u16;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rows = rows_f.clamp(1.0, f32::from(u16::MAX)) as u16;
        (cols, rows)
    }

    #[must_use]
    pub fn last_frame_stats(&self) -> FrameStats {
        self.last_stats
    }

    pub fn render_to_surface(&mut self, snapshot: &FrameSnapshot) -> Result<(), RenderError> {
        if self.surface.is_none() {
            return Err(RenderError::NoSurface);
        }
        self.check_lost()?;

        let (surface_tex, suboptimal) = {
            let Some(surface_state) = &mut self.surface else {
                return Err(RenderError::NoSurface);
            };
            let alpha_mode = alpha_mode_for(snapshot.theme.bg, &surface_state.alpha_modes);
            if surface_state.config.alpha_mode != alpha_mode {
                surface_state.config.alpha_mode = alpha_mode;
                self.surface_needs_reconfigure = true;
            }
            if self.drawables_released {
                surface_state.config.width = self.width_px;
                surface_state.config.height = self.height_px;
                self.drawables_released = false;
                self.surface_needs_reconfigure = true;
            }
            if self.surface_needs_reconfigure {
                surface_state
                    .surface
                    .configure(&self.device, &surface_state.config);
            }
            match surface_state.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(tex) => (tex, false),
                wgpu::CurrentSurfaceTexture::Suboptimal(tex) => (tex, true),
                wgpu::CurrentSurfaceTexture::Outdated => {
                    surface_state
                        .surface
                        .configure(&self.device, &surface_state.config);
                    match surface_state.surface.get_current_texture() {
                        wgpu::CurrentSurfaceTexture::Success(tex) => (tex, false),
                        wgpu::CurrentSurfaceTexture::Suboptimal(tex) => (tex, true),
                        wgpu::CurrentSurfaceTexture::Timeout
                        | wgpu::CurrentSurfaceTexture::Occluded => {
                            self.record_skipped_present();
                            return Ok(());
                        }
                        other => return Err(acquire_error(&other)),
                    }
                }
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    self.record_skipped_present();
                    return Ok(());
                }
                other => return Err(acquire_error(&other)),
            }
        };

        self.prepare_frame(snapshot)?;

        let view = surface_tex
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.upload_to_pipelines(true);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gpu-renderer.surface_encoder"),
            });
        self.pipelines.encode_frame(
            &mut encoder,
            &view,
            snapshot.theme.bg,
            &self.atlas,
            &self.kitty,
        );
        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(surface_tex);
        self.surface_needs_reconfigure = suboptimal;
        self.last_present_skipped = false;
        Ok(())
    }

    fn record_skipped_present(&mut self) {
        self.surface_needs_reconfigure = true;
        self.last_present_skipped = true;
        self.cache_invalidated = true;
    }

    pub fn render_to_offscreen(&mut self, snapshot: &FrameSnapshot) -> Result<(), RenderError> {
        self.render_to_offscreen_async(snapshot)?;
        self.wait_idle()
    }

    pub fn render_to_offscreen_async(
        &mut self,
        snapshot: &FrameSnapshot,
    ) -> Result<(), RenderError> {
        self.prepare_frame(snapshot)?;
        self.ensure_offscreen_resources();

        let use_main = self.pipelines.format() == wgpu::TextureFormat::Rgba8Unorm;
        self.upload_to_pipelines(use_main);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gpu-renderer.offscreen_encoder"),
            });
        if let Some(target) = &self.offscreen {
            let active_pipelines = if use_main {
                &self.pipelines
            } else if let Some(off_p) = &self.offscreen_pipelines {
                off_p
            } else {
                &self.pipelines
            };
            active_pipelines.encode_frame(
                &mut encoder,
                target.view(),
                snapshot.theme.bg,
                &self.atlas,
                &self.kitty,
            );
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        let _ = self.device.poll(wgpu::PollType::Poll);
        Ok(())
    }

    pub fn wait_idle(&self) -> Result<(), RenderError> {
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        Ok(())
    }

    pub fn render_to_rgba(&mut self, snapshot: &FrameSnapshot) -> Result<Vec<u8>, RenderError> {
        self.prepare_frame(snapshot)?;
        self.ensure_offscreen_resources();

        let use_main = self.pipelines.format() == wgpu::TextureFormat::Rgba8Unorm;
        self.upload_to_pipelines(use_main);

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("gpu-renderer.readback_encoder"),
            });
        if let Some(target) = &self.offscreen {
            let active_pipelines = if use_main {
                &self.pipelines
            } else if let Some(off_p) = &self.offscreen_pipelines {
                off_p
            } else {
                &self.pipelines
            };
            active_pipelines.encode_frame(
                &mut encoder,
                target.view(),
                snapshot.theme.bg,
                &self.atlas,
                &self.kitty,
            );
            target.encode_copy_to_readback(&mut encoder);
        }
        self.queue.submit(std::iter::once(encoder.finish()));

        let Some(target) = &self.offscreen else {
            return Err(RenderError::Readback(
                "offscreen target unavailable".to_owned(),
            ));
        };
        target.read_rgba(&self.device)
    }

    fn ensure_offscreen_resources(&mut self) {
        let needs_target = self
            .offscreen
            .as_ref()
            .is_none_or(|t| t.dimensions() != (self.width_px, self.height_px));
        if needs_target {
            self.offscreen = Some(OffscreenTarget::new(
                &self.device,
                self.width_px,
                self.height_px,
            ));
        }
        if self.pipelines.format() != wgpu::TextureFormat::Rgba8Unorm
            && self.offscreen_pipelines.is_none()
        {
            let (off_p, _, _) = GpuPipelines::new(&self.device, wgpu::TextureFormat::Rgba8Unorm);
            self.offscreen_pipelines = Some(off_p);
        }
    }

    fn prepare_frame(&mut self, snapshot: &FrameSnapshot) -> Result<(), RenderError> {
        self.check_lost()?;
        let metrics = self.shaper.metrics();
        let row_count = usize::from(snapshot.rows).min(snapshot.rows_data.len());
        let theme_changed = self.cached_theme.as_ref() != Some(&snapshot.theme);
        let cols_changed = self.cached_cols != snapshot.cols;
        let atlas_changed = self.cached_atlas_gen != self.atlas.generation();
        let mut force_all = self.cache_invalidated
            || snapshot.dirty
            || theme_changed
            || cols_changed
            || atlas_changed;

        if self.row_cache.len() != row_count {
            self.row_cache.resize_with(row_count, CachedRow::default);
            force_all = true;
        }

        let mut rows_shaped = 0usize;
        let mut rows_reused = 0usize;
        let gen_before = self.atlas.generation();

        if force_all {
            for row_idx in 0..row_count {
                let Some(row) = snapshot.rows_data.get(row_idx) else {
                    break;
                };
                let Some(cached) = self.row_cache.get_mut(row_idx) else {
                    break;
                };
                let row_u16 = u16::try_from(row_idx).unwrap_or(u16::MAX);
                self.shaper.shape_row(
                    row_u16,
                    snapshot.cols,
                    row,
                    &snapshot.theme,
                    &self.device,
                    &self.queue,
                    &mut self.atlas,
                    cached,
                )?;
                rows_shaped += 1;
            }
        } else {
            self.next_row_cache
                .resize_with(row_count, CachedRow::default);
            for row_idx in 0..row_count {
                let Some(row) = snapshot.rows_data.get(row_idx) else {
                    break;
                };
                let row_u16 = u16::try_from(row_idx).unwrap_or(u16::MAX);
                let matched_src = if !row.dirty && row.row_id != [0, 0] {
                    if self
                        .row_cache
                        .get(row_idx)
                        .is_some_and(|c| c.row_id == row.row_id)
                    {
                        Some(row_idx)
                    } else {
                        self.row_cache.iter().position(|c| c.row_id == row.row_id)
                    }
                } else {
                    None
                };

                if let Some(src_idx) = matched_src {
                    if let (Some(src), Some(dst)) = (
                        self.row_cache.get_mut(src_idx),
                        self.next_row_cache.get_mut(row_idx),
                    ) {
                        std::mem::swap(src, dst);
                        src.row_id = [0, 0];
                        dst.shift_to_row(row_u16, metrics.cell_height_px);
                        rows_reused += 1;
                    }
                } else if let Some(dst) = self.next_row_cache.get_mut(row_idx) {
                    self.shaper.shape_row(
                        row_u16,
                        snapshot.cols,
                        row,
                        &snapshot.theme,
                        &self.device,
                        &self.queue,
                        &mut self.atlas,
                        dst,
                    )?;
                    rows_shaped += 1;
                }
            }
            std::mem::swap(&mut self.row_cache, &mut self.next_row_cache);
        }

        if self.atlas.generation() != gen_before {
            rows_shaped = 0;
            rows_reused = 0;
            for row_idx in 0..row_count {
                let Some(row) = snapshot.rows_data.get(row_idx) else {
                    break;
                };
                let Some(cached) = self.row_cache.get_mut(row_idx) else {
                    break;
                };
                let row_u16 = u16::try_from(row_idx).unwrap_or(u16::MAX);
                self.shaper.shape_row(
                    row_u16,
                    snapshot.cols,
                    row,
                    &snapshot.theme,
                    &self.device,
                    &self.queue,
                    &mut self.atlas,
                    cached,
                )?;
                rows_shaped += 1;
            }
        }

        self.cached_theme = Some(snapshot.theme.clone());
        self.cached_cols = snapshot.cols;
        self.cached_atlas_gen = self.atlas.generation();
        self.cache_invalidated = false;

        self.staging_bg.clear();
        self.staging_fg_rects.clear();
        self.staging_glyphs.clear();
        self.staging_block_cursor.clear();
        self.staging_cursor_rects.clear();

        for cached in &self.row_cache {
            self.staging_bg.extend_from_slice(&cached.bg_rects);
            self.staging_fg_rects.extend_from_slice(&cached.fg_rects);
            self.staging_glyphs.extend_from_slice(&cached.glyphs);
        }

        emit_turn_gutter_marks(
            &snapshot.gutter_marks,
            snapshot.rows,
            metrics,
            &mut self.staging_bg,
        );

        if snapshot.cursor.visible && snapshot.cursor.style == CursorStyle::Block {
            emit_cursor_rect(
                snapshot.cursor,
                snapshot.cols,
                snapshot.rows,
                metrics,
                &mut self.staging_block_cursor,
            );
            contrast_block_cursor_glyphs(snapshot.cursor, metrics, &mut self.staging_glyphs);
        } else {
            emit_cursor_rect(
                snapshot.cursor,
                snapshot.cols,
                snapshot.rows,
                metrics,
                &mut self.staging_cursor_rects,
            );
        }

        self.kitty.prepare(
            &self.device,
            &self.queue,
            &snapshot.images,
            &snapshot.placements,
            metrics,
        );

        self.last_stats = FrameStats {
            rows_shaped,
            rows_reused,
            bg_instances: self.staging_bg.len(),
            fg_rect_instances: self
                .staging_fg_rects
                .len()
                .saturating_add(self.staging_block_cursor.len())
                .saturating_add(self.staging_cursor_rects.len()),
            glyph_instances: self.staging_glyphs.len(),
            kitty_draws: self.kitty.total_draws(),
        };

        Ok(())
    }

    fn upload_to_pipelines(&mut self, use_main: bool) {
        let target = if use_main {
            &mut self.pipelines
        } else if let Some(off_p) = &mut self.offscreen_pipelines {
            off_p
        } else {
            &mut self.pipelines
        };

        let is_srgb = if is_srgb_format(target.format()) {
            1.0
        } else {
            0.0
        };
        let alpha_sz = self.atlas.alpha_size();
        let color_sz = self.atlas.color_size();
        target.update_uniforms(
            &self.queue,
            [
                self.width_px as f32,
                self.height_px as f32,
                alpha_sz,
                alpha_sz,
                color_sz,
                color_sz,
                self.padding_px[0],
                self.padding_px[1],
                is_srgb,
                self.shaper.metrics().dpr,
                0.0,
                0.0,
            ],
        );

        target
            .bg_buffer
            .write(&self.device, &self.queue, &self.staging_bg);
        target
            .block_cursor_buffer
            .write(&self.device, &self.queue, &self.staging_block_cursor);
        target
            .fg_rect_buffer
            .write(&self.device, &self.queue, &self.staging_fg_rects);
        target
            .glyph_buffer
            .write(&self.device, &self.queue, &self.staging_glyphs);
        target
            .cursor_rect_buffer
            .write(&self.device, &self.queue, &self.staging_cursor_rects);
        target
            .kitty_instance_buffer
            .write(&self.device, &self.queue, self.kitty.instances());
    }
}

fn contrast_block_cursor_glyphs(
    cursor: crate::types::CursorState,
    metrics: CellMetrics,
    glyphs: &mut [GlyphInstance],
) {
    let cx0 = f32::from(cursor.col) * metrics.cell_width_px;
    let cy0 = f32::from(cursor.row) * metrics.cell_height_px;
    let cx1 = cx0 + metrics.cell_width_px;
    let cy1 = cy0 + metrics.cell_height_px;

    let lum = 0.2126 * f32::from(cursor.color.r)
        + 0.7152 * f32::from(cursor.color.g)
        + 0.0722 * f32::from(cursor.color.b);
    let contrast = if lum > 140.0 {
        Rgba::BLACK.to_f32_array()
    } else {
        Rgba::WHITE.to_f32_array()
    };

    for g in glyphs.iter_mut() {
        let is_color = g[12] > 0.5;
        if is_color {
            continue;
        }
        let gx = g[0] + g[2] * 0.5;
        let gy = g[1] + g[3] * 0.5;
        if gx >= cx0 && gx < cx1 && gy >= cy0 && gy < cy1 {
            g[8] = contrast[0];
            g[9] = contrast[1];
            g[10] = contrast[2];
            g[11] = contrast[3];
        }
    }
}

fn watch_loss(device: &wgpu::Device) -> Arc<AtomicBool> {
    let lost = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&lost);
    device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
    lost
}

fn acquire_error(status: &wgpu::CurrentSurfaceTexture) -> RenderError {
    match status {
        wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => {
            RenderError::Lost
        }
        other => RenderError::SurfaceAcquire(format!("{other:?}")),
    }
}

fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("gpu-renderer.device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        default_queue: wgpu::QueueDescriptor::default(),
    }))
    .map_err(|e| RenderError::DeviceCreation(e.to_string()))
}

fn pick_surface_format(
    formats: &[wgpu::TextureFormat],
) -> Result<wgpu::TextureFormat, RenderError> {
    let preferred = [
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8UnormSrgb,
        wgpu::TextureFormat::Rgba8UnormSrgb,
    ];
    for p in preferred {
        if formats.contains(&p) {
            return Ok(p);
        }
    }
    formats.first().copied().ok_or(RenderError::NoSurfaceFormat)
}

fn alpha_mode_for(bg: Rgba, modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if bg.a == u8::MAX && modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        wgpu::CompositeAlphaMode::Opaque
    } else {
        pick_alpha_mode(modes)
    }
}

fn pick_alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        wgpu::CompositeAlphaMode::PreMultiplied
    } else if modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
        wgpu::CompositeAlphaMode::PostMultiplied
    } else {
        modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }
}

fn validate_dimensions(width: u32, height: u32, dpr: f32) -> Result<(), RenderError> {
    if width == 0 || height == 0 || !dpr.is_finite() || dpr <= 0.0 {
        return Err(RenderError::InvalidDimensions { width, height, dpr });
    }
    Ok(())
}
