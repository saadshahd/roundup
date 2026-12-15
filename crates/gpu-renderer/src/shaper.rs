//! Font measurement, terminal row shaping (`cosmic-text` + `harfrust` + `unicode-bidi`),
//! and per-row GPU instance generation.

use cosmic_text::{
    Attrs, Buffer, CacheKey, Family, FontSystem, Metrics, Shaping, Style, Weight, Wrap,
};
use rustc_hash::FxHashMap;

use crate::atlas::{CachedGlyph, GlyphAtlas, GlyphInstance, glyph_instance};
use crate::box_drawing::{
    RECT_KIND_CURLY, RECT_KIND_DASHED, RECT_KIND_DOTTED, RECT_KIND_HOLLOW, RectInstance,
    emit_geometric_cell, solid_rect, styled_rect,
};
use crate::error::RenderError;
use crate::types::{
    CellFlags, CellMetrics, CursorState, CursorStyle, FontConfig, RenderCell, RenderRow, Rgba,
    ThemePalette, TurnGutterMark,
};

/// Pre-built GPU instances for one cached terminal row.
#[derive(Clone, Debug, Default)]
pub struct CachedRow {
    pub row_id: [u64; 2],
    pub bg_rects: Vec<RectInstance>,
    pub fg_rects: Vec<RectInstance>,
    pub glyphs: Vec<GlyphInstance>,
}

#[derive(Clone, Copy, Debug)]
struct CachedRunGlyph {
    start: usize,
    x: f32,
    phys_x: i32,
    phys_y: i32,
    cache_key: CacheKey,
}

#[derive(Clone, Debug)]
struct CachedShapedRun {
    line_w: f32,
    glyphs: Vec<CachedRunGlyph>,
}

const MAX_SHAPED_RUN_CACHE: usize = 1024;

/// Reusable shaping engine holding the `cosmic-text` `FontSystem` and scratch buffers.
pub struct RowShaper {
    font_system: FontSystem,
    font_config: FontConfig,
    resolved_family: Option<String>,
    metrics: CellMetrics,
    shape_buffer: Buffer,
    run_text: String,
    run_byte_cols: Vec<(usize, u16, Rgba)>,
    /// Pre-shaped `CacheKey` lookup for printable ASCII `0x21..=0x7e` across 4 `(bold, italic)` styles.
    ascii_keys: [[Option<Option<CacheKey>>; 94]; 4],
    /// Shaped-run cache for ligatures, combining clusters, and repeated BiDi/non-ASCII runs.
    run_cache: FxHashMap<(String, bool, bool), CachedShapedRun>,
}

impl RowShaper {
    pub fn new(font: FontConfig) -> Result<Self, RenderError> {
        validate_font(&font)?;
        let mut font_system = FontSystem::new();
        let resolved_family = resolve_font_family(&font_system, &font.family);
        let metrics = measure_metrics(&mut font_system, &font, resolved_family.as_deref());
        let font_size_px = (font.size_pt * font.dpr).max(1.0);
        let shape_buffer = Buffer::new(
            &mut font_system,
            Metrics::new(font_size_px, metrics.cell_height_px),
        );

        Ok(Self {
            font_system,
            font_config: font,
            resolved_family,
            metrics,
            shape_buffer,
            run_text: String::with_capacity(256),
            run_byte_cols: Vec::with_capacity(128),
            ascii_keys: [[None; 94]; 4],
            run_cache: FxHashMap::default(),
        })
    }

    #[must_use]
    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    #[must_use]
    pub fn font_config(&self) -> &FontConfig {
        &self.font_config
    }

    pub fn set_font(&mut self, font: FontConfig) -> Result<(), RenderError> {
        validate_font(&font)?;
        let resolved_family = resolve_font_family(&self.font_system, &font.family);
        let metrics = measure_metrics(&mut self.font_system, &font, resolved_family.as_deref());
        let font_size_px = (font.size_pt * font.dpr).max(1.0);
        self.shape_buffer
            .set_metrics(Metrics::new(font_size_px, metrics.cell_height_px));
        self.font_config = font;
        self.resolved_family = resolved_family;
        self.metrics = metrics;
        self.ascii_keys = [[None; 94]; 4];
        self.run_cache.clear();
        Ok(())
    }

    pub fn set_dpr(&mut self, dpr: f32) -> Result<(), RenderError> {
        if !dpr.is_finite() || dpr <= 0.0 {
            return Err(RenderError::InvalidFont {
                size_pt: self.font_config.size_pt,
                line_height: self.font_config.line_height,
                dpr,
            });
        }
        if (self.font_config.dpr - dpr).abs() < f32::EPSILON {
            return Ok(());
        }
        let mut updated = self.font_config.clone();
        updated.dpr = dpr;
        self.set_font(updated)
    }

    /// Shape a single terminal row into `out`, populating backgrounds, decorations,
    /// box-drawing primitives, and rasterized glyph atlas quads.
    #[allow(clippy::too_many_arguments)]
    pub fn shape_row(
        &mut self,
        row_index: u16,
        cols: u16,
        row: &RenderRow,
        theme: &ThemePalette,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut CachedRow,
    ) -> Result<(), RenderError> {
        out.row_id = row.row_id;
        out.bg_rects.clear();
        out.fg_rects.clear();
        out.glyphs.clear();

        let cell_w = self.metrics.cell_width_px;
        let cell_h = self.metrics.cell_height_px;
        let y_px = f32::from(row_index) * cell_h;
        let limit = usize::from(cols).min(row.cells.len());

        // 1. Coalesce non-default cell backgrounds + emit selection highlight overlay.
        self.emit_row_backgrounds(y_px, row, limit, theme, &mut out.bg_rects);

        // 2. Emit per-cell decorations (underlines, curly, double, dotted, dashed, strikethrough)
        //    across every cell before grouping into text runs.
        for col_idx in 0..limit {
            let Some(cell) = row.cells.get(col_idx) else {
                break;
            };
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                continue;
            }
            let col_u16 = u16::try_from(col_idx).unwrap_or(u16::MAX);
            let x_px = f32::from(col_u16) * cell_w;
            let span_cols: u16 = if cell.flags.contains(CellFlags::WIDE) { 2 } else { 1 };
            let span_w = f32::from(span_cols) * cell_w;
            let (fg, _bg) = resolve_cell_colors(cell, theme);
            self.emit_cell_decorations(x_px, y_px, span_w, cell, fg, &mut out.fg_rects);
        }

        // 3. Emit box-drawing / block-element geometry and shape text runs.
        let mut col_idx = 0usize;
        while col_idx < limit {
            let Some(cell) = row.cells.get(col_idx) else {
                break;
            };
            let col_u16 = u16::try_from(col_idx).unwrap_or(u16::MAX);
            let x_px = f32::from(col_u16) * cell_w;

            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                col_idx += 1;
                continue;
            }

            let span_cols: u16 = if cell.flags.contains(CellFlags::WIDE) { 2 } else { 1 };
            let span_w = f32::from(span_cols) * cell_w;
            let (fg, _bg) = resolve_cell_colors(cell, theme);

            if let Some(ch) = cell.text.single_char()
                && emit_geometric_cell(
                    ch,
                    [x_px, y_px, span_w, cell_h],
                    self.metrics.dpr,
                    fg,
                    &mut out.fg_rects,
                )
            {
                col_idx += usize::from(span_cols);
                continue;
            }

            // Skip blank cells quickly.
            if cell.text.is_blank() {
                col_idx += 1;
                continue;
            }

            // Wide cell or multi-codepoint emoji cluster: shape individually and fit into its box.
            let is_wide = cell.flags.contains(CellFlags::WIDE) || cell_looks_wide(cell);
            if is_wide {
                self.shape_single_wide_cell(
                    cell,
                    x_px,
                    y_px,
                    span_w,
                    fg,
                    device,
                    queue,
                    atlas,
                    &mut out.glyphs,
                )?;
                col_idx += usize::from(span_cols);
                continue;
            }

            // Collect a contiguous run of narrow text cells sharing bold/italic style.
            // Include single spaces inside an RTL run so Arabic phrases like "مرحبا بالعالم"
            // shape as a single BiDi paragraph.
            let run_bold = cell.flags.contains(CellFlags::BOLD);
            let run_italic = cell.flags.contains(CellFlags::ITALIC);
            let run_start_col = col_u16;
            let mut run_end_idx = col_idx;
            let mut has_rtl = cell_has_rtl(cell);

            while run_end_idx < limit {
                let Some(c) = row.cells.get(run_end_idx) else {
                    break;
                };
                if c.flags.contains(CellFlags::WIDE)
                    || c.flags.contains(CellFlags::WIDE_SPACER)
                    || cell_looks_wide(c)
                {
                    break;
                }
                if c.flags.contains(CellFlags::BOLD) != run_bold
                    || c.flags.contains(CellFlags::ITALIC) != run_italic
                {
                    break;
                }
                if let Some(ch) = c.text.single_char()
                    && is_box_or_block_char(ch)
                {
                    break;
                }
                if c.text.is_blank() {
                    // Keep an interior space if we are inside an RTL run and the next cell is also RTL.
                    let keep_rtl_space = has_rtl
                        && row
                            .cells
                            .get(run_end_idx + 1)
                            .is_some_and(cell_has_rtl);
                    if !keep_rtl_space {
                        break;
                    }
                } else if cell_has_rtl(c) {
                    has_rtl = true;
                }
                run_end_idx += 1;
            }

            let run_slice = row.cells.get(col_idx..run_end_idx).unwrap_or(&[]);
            self.shape_text_run(
                run_slice,
                run_start_col,
                y_px,
                run_bold,
                run_italic,
                has_rtl,
                theme,
                device,
                queue,
                atlas,
                &mut out.glyphs,
            )?;

            col_idx = run_end_idx;
        }

        Ok(())
    }

    fn emit_row_backgrounds(
        &self,
        y_px: f32,
        row: &RenderRow,
        limit: usize,
        theme: &ThemePalette,
        out: &mut Vec<RectInstance>,
    ) {
        let cell_w = self.metrics.cell_width_px;
        let cell_h = self.metrics.cell_height_px;
        // Coalesce adjacent cells with identical non-default background colour.
        let mut active_bg: Option<(u16, u16, Rgba)> = None;
        for col_idx in 0..limit {
            let Some(cell) = row.cells.get(col_idx) else {
                break;
            };
            let col = u16::try_from(col_idx).unwrap_or(u16::MAX);
            let (_fg, bg) = resolve_cell_colors(cell, theme);
            let needs_bg = bg != theme.bg && bg.a > 0;
            match (&mut active_bg, needs_bg) {
                (Some((_start, end, prev_bg)), true) if *prev_bg == bg => {
                    *end = col.saturating_add(1);
                }
                (Some((start, end, prev_bg)), true) => {
                    out.push(solid_rect(
                        f32::from(*start) * cell_w,
                        y_px,
                        f32::from(end.saturating_sub(*start)) * cell_w,
                        cell_h,
                        *prev_bg,
                    ));
                    active_bg = Some((col, col.saturating_add(1), bg));
                }
                (None, true) => {
                    active_bg = Some((col, col.saturating_add(1), bg));
                }
                (Some((start, end, prev_bg)), false) => {
                    out.push(solid_rect(
                        f32::from(*start) * cell_w,
                        y_px,
                        f32::from(end.saturating_sub(*start)) * cell_w,
                        cell_h,
                        *prev_bg,
                    ));
                    active_bg = None;
                }
                (None, false) => {}
            }
        }
        if let Some((start, end, prev_bg)) = active_bg {
            out.push(solid_rect(
                f32::from(start) * cell_w,
                y_px,
                f32::from(end.saturating_sub(start)) * cell_w,
                cell_h,
                prev_bg,
            ));
        }

        // Coalesce selection highlights on top of cell backgrounds in Pass 1.
        let mut sel_run: Option<(u16, u16)> = None;
        for col_idx in 0..limit {
            let Some(cell) = row.cells.get(col_idx) else {
                break;
            };
            let col = u16::try_from(col_idx).unwrap_or(u16::MAX);
            let selected = cell.flags.contains(CellFlags::SELECTED);
            match (&mut sel_run, selected) {
                (Some((_, end)), true) => *end = col.saturating_add(1),
                (None, true) => sel_run = Some((col, col.saturating_add(1))),
                (Some((start, end)), false) => {
                    out.push(solid_rect(
                        f32::from(*start) * cell_w,
                        y_px,
                        f32::from(end.saturating_sub(*start)) * cell_w,
                        cell_h,
                        theme.selection_bg,
                    ));
                    sel_run = None;
                }
                (None, false) => {}
            }
        }
        if let Some((start, end)) = sel_run {
            out.push(solid_rect(
                f32::from(start) * cell_w,
                y_px,
                f32::from(end.saturating_sub(start)) * cell_w,
                cell_h,
                theme.selection_bg,
            ));
        }
    }

    fn emit_cell_decorations(
        &self,
        x_px: f32,
        y_px: f32,
        w_px: f32,
        cell: &RenderCell,
        fg: Rgba,
        out: &mut Vec<RectInstance>,
    ) {
        let dec_color = cell.underline_color.unwrap_or(fg);
        let thick = self.metrics.underline_thickness_px;
        let ul_y = y_px + self.metrics.underline_offset_px;

        if cell.flags.contains(CellFlags::CURLY_UNDERLINE) {
            let band_h = (thick * 3.0).max(3.0 * self.metrics.dpr);
            let top = (ul_y - thick).min(y_px + self.metrics.cell_height_px - band_h);
            out.push(styled_rect(
                [x_px, top, w_px, band_h],
                dec_color,
                [
                    RECT_KIND_CURLY,
                    thick,
                    (self.metrics.cell_width_px * 0.75).max(4.0),
                    x_px,
                ],
            ));
        } else if cell.flags.contains(CellFlags::DOUBLE_UNDERLINE) {
            out.push(solid_rect(x_px, ul_y - thick, w_px, thick, dec_color));
            out.push(solid_rect(
                x_px,
                (ul_y + thick).min(y_px + self.metrics.cell_height_px - thick),
                w_px,
                thick,
                dec_color,
            ));
        } else if cell.flags.contains(CellFlags::DOTTED_UNDERLINE) {
            out.push(styled_rect(
                [x_px, ul_y, w_px, thick],
                dec_color,
                [RECT_KIND_DOTTED, thick, (thick * 2.5).max(3.0), x_px],
            ));
        } else if cell.flags.contains(CellFlags::DASHED_UNDERLINE) {
            out.push(styled_rect(
                [x_px, ul_y, w_px, thick],
                dec_color,
                [
                    RECT_KIND_DASHED,
                    thick,
                    (self.metrics.cell_width_px * 0.65).max(4.0),
                    x_px,
                ],
            ));
        } else if cell.flags.contains(CellFlags::UNDERLINE) {
            out.push(solid_rect(x_px, ul_y, w_px, thick, dec_color));
        }

        if cell.flags.contains(CellFlags::STRIKETHROUGH) {
            let strike_y = y_px + self.metrics.strikethrough_offset_px;
            out.push(solid_rect(x_px, strike_y, w_px, thick, fg));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_single_wide_cell(
        &mut self,
        cell: &RenderCell,
        x_px: f32,
        y_px: f32,
        box_w: f32,
        fg: Rgba,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut Vec<GlyphInstance>,
    ) -> Result<(), RenderError> {
        let mut utf8_buf = [0u8; 4];
        let text = cell.text.as_str(&mut utf8_buf);
        if text.is_empty() {
            return Ok(());
        }
        let attrs = build_attrs(
            self.resolved_family.as_deref(),
            self.font_config.weight,
            cell.flags.contains(CellFlags::BOLD),
            cell.flags.contains(CellFlags::ITALIC),
        );
        self.shape_buffer.set_wrap(Wrap::None);
        self.shape_buffer
            .set_text(text, &attrs, Shaping::Advanced, None);
        self.shape_buffer
            .shape_until_scroll(&mut self.font_system, false);

        let cell_h = self.metrics.cell_height_px;
        let baseline_y = y_px + self.metrics.baseline_px;
        let fg_arr = fg.to_f32_array();

        for run in self.shape_buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let cached = atlas.get_or_rasterize(
                    device,
                    queue,
                    &mut self.font_system,
                    physical.cache_key,
                )?;
                if let CachedGlyph::Present {
                    u0,
                    v0,
                    u1,
                    v1,
                    left,
                    top,
                    width,
                    height,
                    is_color,
                } = cached
                {
                    let gw = width as f32;
                    let gh = height as f32;
                    if is_color {
                        // Fit color emoji cleanly inside the 2-column cell box while preserving aspect ratio.
                        let pad = self.metrics.dpr.max(1.0);
                        let max_w = (box_w - pad).max(1.0);
                        let max_h = (cell_h - pad).max(1.0);
                        let scale = (max_w / gw).min(max_h / gh).min(1.0);
                        let draw_w = (gw * scale).round().max(1.0);
                        let draw_h = (gh * scale).round().max(1.0);
                        let draw_x = x_px + ((box_w - draw_w) * 0.5).floor();
                        let draw_y = y_px + ((cell_h - draw_h) * 0.5).floor();
                        out.push(glyph_instance(
                            draw_x, draw_y, draw_w, draw_h, u0, v0, u1, v1, fg_arr, true,
                        ));
                    } else {
                        let scale = if gw > box_w { box_w / gw } else { 1.0 };
                        let draw_w = (gw * scale).round().max(1.0);
                        let draw_h = (gh * scale).round().max(1.0);
                        let draw_x = if gw > box_w {
                            x_px
                        } else {
                            x_px + (left as f32) + ((box_w - glyph.w).max(0.0) * 0.5).floor()
                        };
                        let draw_y = (baseline_y - (top as f32) * scale).round();
                        out.push(glyph_instance(
                            draw_x, draw_y, draw_w, draw_h, u0, v0, u1, v1, fg_arr, false,
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn shape_text_run(
        &mut self,
        cells: &[RenderCell],
        run_start_col: u16,
        y_px: f32,
        bold: bool,
        italic: bool,
        has_rtl: bool,
        theme: &ThemePalette,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut Vec<GlyphInstance>,
    ) -> Result<(), RenderError> {
        self.run_text.clear();
        self.run_byte_cols.clear();

        let mut utf8_buf = [0u8; 4];
        for (offset, cell) in cells.iter().enumerate() {
            let col = run_start_col.saturating_add(u16::try_from(offset).unwrap_or(0));
            let (fg, _) = resolve_cell_colors(cell, theme);
            let byte_start = self.run_text.len();
            self.run_byte_cols.push((byte_start, col, fg));
            let s = cell.text.as_str(&mut utf8_buf);
            if s.is_empty() {
                self.run_text.push(' ');
            } else {
                self.run_text.push_str(s);
            }
        }

        if self.run_text.is_empty() {
            return Ok(());
        }

        // Fast path for plain printable ASCII runs with no consecutive ligature-forming punctuation:
        // avoids HarfBuzz + BiDi shaping while reusing the exact cosmic-text CacheKey & atlas entry.
        if !has_rtl && is_ascii_fast_path(self.run_text.as_bytes()) {
            return self.emit_ascii_fast_run(
                cells,
                run_start_col,
                y_px,
                bold,
                italic,
                theme,
                device,
                queue,
                atlas,
                out,
            );
        }

        let cache_key = (self.run_text.clone(), bold, italic);
        let shaped = if let Some(hit) = self.run_cache.get(&cache_key) {
            hit.clone()
        } else {
            let attrs = build_attrs(
                self.resolved_family.as_deref(),
                self.font_config.weight,
                bold,
                italic,
            );
            self.shape_buffer.set_wrap(Wrap::None);
            self.shape_buffer
                .set_text(&self.run_text, &attrs, Shaping::Advanced, None);
            self.shape_buffer
                .shape_until_scroll(&mut self.font_system, false);

            let mut line_w = 0.0f32;
            let mut glyphs = Vec::new();
            for layout_run in self.shape_buffer.layout_runs() {
                line_w = line_w.max(layout_run.line_w);
                for glyph in layout_run.glyphs {
                    let physical = glyph.physical((0.0, 0.0), 1.0);
                    glyphs.push(CachedRunGlyph {
                        start: glyph.start,
                        x: glyph.x,
                        phys_x: physical.x,
                        phys_y: physical.y,
                        cache_key: physical.cache_key,
                    });
                }
            }
            let entry = CachedShapedRun { line_w, glyphs };
            if self.run_cache.len() >= MAX_SHAPED_RUN_CACHE {
                self.run_cache.clear();
            }
            self.run_cache.insert(cache_key, entry.clone());
            entry
        };

        let cell_w = self.metrics.cell_width_px;
        let cell_h = self.metrics.cell_height_px;
        let baseline_y = y_px + self.metrics.baseline_px;
        let run_origin_x = f32::from(run_start_col) * cell_w;
        let run_span_w = (cells.len() as f32) * cell_w;

        let shaped_w = shaped.line_w.max(1.0);
        // For RTL/Arabic runs, preserve HarfBuzz/BiDi connected cursor positions inside the run span.
        let rtl_x_scale = if has_rtl && shaped_w > run_span_w {
            run_span_w / shaped_w
        } else {
            1.0
        };
        let rtl_x_offset = if has_rtl && shaped_w < run_span_w {
            run_span_w - shaped_w
        } else {
            0.0
        };

        let mut last_cluster_start: Option<usize> = None;
        let mut cluster_anchor_x: f32 = run_origin_x;
        let mut cluster_first_glyph_x: f32 = 0.0;

        for glyph in &shaped.glyphs {
            let (cell_col, fg) = lookup_cell_for_byte(&self.run_byte_cols, glyph.start);
            let fg_arr = fg.to_f32_array();

            let draw_origin_x = if has_rtl {
                run_origin_x + rtl_x_offset + glyph.x * rtl_x_scale
            } else {
                if last_cluster_start != Some(glyph.start) {
                    last_cluster_start = Some(glyph.start);
                    cluster_anchor_x = f32::from(cell_col) * cell_w;
                    cluster_first_glyph_x = glyph.x;
                }
                cluster_anchor_x + (glyph.x - cluster_first_glyph_x)
            };

            let cached = atlas.get_or_rasterize(
                device,
                queue,
                &mut self.font_system,
                glyph.cache_key,
            )?;
            if let CachedGlyph::Present {
                u0,
                v0,
                u1,
                v1,
                left,
                top,
                width,
                height,
                is_color,
            } = cached
            {
                let gw = width as f32;
                let gh = height as f32;
                if is_color {
                    let scale = (cell_w / gw).min(cell_h / gh).min(1.0);
                    let draw_w = (gw * scale).round().max(1.0);
                    let draw_h = (gh * scale).round().max(1.0);
                    let gx = draw_origin_x + ((cell_w - draw_w) * 0.5).floor();
                    let gy = y_px + ((cell_h - draw_h) * 0.5).floor();
                    out.push(glyph_instance(
                        gx, gy, draw_w, draw_h, u0, v0, u1, v1, fg_arr, true,
                    ));
                } else {
                    let gx = (draw_origin_x + (glyph.phys_x as f32) - glyph.x.trunc()
                        + (left as f32))
                        .round();
                    let gy = (baseline_y - (top as f32) + (glyph.phys_y as f32)).round();
                    out.push(glyph_instance(
                        gx, gy, gw, gh, u0, v0, u1, v1, fg_arr, false,
                    ));
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_ascii_fast_run(
        &mut self,
        cells: &[RenderCell],
        run_start_col: u16,
        y_px: f32,
        bold: bool,
        italic: bool,
        theme: &ThemePalette,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut Vec<GlyphInstance>,
    ) -> Result<(), RenderError> {
        let style_idx = (usize::from(bold) << 1) | usize::from(italic);
        let cell_w = self.metrics.cell_width_px;
        let baseline_y = y_px + self.metrics.baseline_px;

        for (offset, cell) in cells.iter().enumerate() {
            let Some(ch) = cell.text.single_char() else {
                continue;
            };
            let byte = ch as u32;
            if !(0x21..=0x7e).contains(&byte) {
                continue;
            }
            let ascii_idx = (byte - 0x21) as usize;
            let cached_key = self
                .ascii_keys
                .get(style_idx)
                .and_then(|table| table.get(ascii_idx))
                .copied()
                .flatten();

            let cache_key = match cached_key {
                Some(entry) => entry,
                None => {
                    let resolved = self.resolve_ascii_cache_key(ch, bold, italic);
                    if let Some(slot) = self
                        .ascii_keys
                        .get_mut(style_idx)
                        .and_then(|table| table.get_mut(ascii_idx))
                    {
                        *slot = Some(resolved);
                    }
                    resolved
                }
            };

            let Some(key) = cache_key else {
                continue;
            };

            let cached = atlas.get_or_rasterize(device, queue, &mut self.font_system, key)?;
            if let CachedGlyph::Present {
                u0,
                v0,
                u1,
                v1,
                left,
                top,
                width,
                height,
                is_color,
            } = cached
            {
                let col = run_start_col.saturating_add(u16::try_from(offset).unwrap_or(0));
                let (fg, _) = resolve_cell_colors(cell, theme);
                let fg_arr = fg.to_f32_array();
                let gx = (f32::from(col) * cell_w + (left as f32)).round();
                let gy = (baseline_y - (top as f32)).round();
                out.push(glyph_instance(
                    gx,
                    gy,
                    width as f32,
                    height as f32,
                    u0,
                    v0,
                    u1,
                    v1,
                    fg_arr,
                    is_color,
                ));
            }
        }
        Ok(())
    }

    fn resolve_ascii_cache_key(
        &mut self,
        ch: char,
        bold: bool,
        italic: bool,
    ) -> Option<cosmic_text::CacheKey> {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let attrs = build_attrs(
            self.resolved_family.as_deref(),
            self.font_config.weight,
            bold,
            italic,
        );
        self.shape_buffer.set_wrap(Wrap::None);
        self.shape_buffer.set_text(s, &attrs, Shaping::Basic, None);
        self.shape_buffer
            .shape_until_scroll(&mut self.font_system, false);
        for run in self.shape_buffer.layout_runs() {
            if let Some(glyph) = run.glyphs.first() {
                return Some(glyph.physical((0.0, 0.0), 1.0).cache_key);
            }
        }
        None
    }
}

fn is_ligature_punct(b: u8) -> bool {
    !b.is_ascii_alphanumeric()
        && !matches!(b, b'_' | b',' | b';' | b'(' | b')' | b'[' | b']' | b'{' | b'}')
}

fn is_ascii_fast_path(bytes: &[u8]) -> bool {
    let mut prev_punct = false;
    for &b in bytes {
        if !(0x21..=0x7e).contains(&b) {
            return false;
        }
        let punct = is_ligature_punct(b);
        if prev_punct && punct {
            return false;
        }
        prev_punct = punct;
    }
    true
}

fn build_attrs(resolved_family: Option<&str>, base_weight: u16, bold: bool, italic: bool) -> Attrs<'_> {
    let family = match resolved_family {
        Some(name) => Family::Name(name),
        None => Family::Monospace,
    };
    let weight = if bold {
        Weight(base_weight.saturating_add(300).clamp(600, 900))
    } else {
        Weight(base_weight.clamp(100, 900))
    };
    let style = if italic { Style::Italic } else { Style::Normal };
    Attrs::new().family(family).weight(weight).style(style)
}

/// Emit Pass 1 turn gutter vertical bars for all `gutter_marks`.
pub fn emit_turn_gutter_marks(
    marks: &[TurnGutterMark],
    rows: u16,
    metrics: CellMetrics,
    out: &mut Vec<RectInstance>,
) {
    if rows == 0 {
        return;
    }
    let max_row = rows.saturating_sub(1);
    for mark in marks {
        if mark.start_row > max_row {
            continue;
        }
        let start = mark.start_row;
        let end = mark.end_row.min(max_row);
        if end < start {
            continue;
        }
        let bar_w = if mark.selected {
            (3.0 * metrics.dpr).round().max(2.0)
        } else {
            (2.0 * metrics.dpr).round().max(1.0)
        };
        let y = f32::from(start) * metrics.cell_height_px;
        let h = f32::from(end.saturating_sub(start).saturating_add(1)) * metrics.cell_height_px;
        out.push(solid_rect(0.0, y, bar_w, h, mark.color));
    }
}

/// Emit Pass 2 cursor rect (`Block`, `Bar`, `Underline`, or `Hollow`).
pub fn emit_cursor_rect(
    cursor: CursorState,
    cols: u16,
    rows: u16,
    metrics: CellMetrics,
    out: &mut Vec<RectInstance>,
) {
    if !cursor.visible || cursor.col >= cols || cursor.row >= rows {
        return;
    }
    let x = f32::from(cursor.col) * metrics.cell_width_px;
    let y = f32::from(cursor.row) * metrics.cell_height_px;
    let w = metrics.cell_width_px;
    let h = metrics.cell_height_px;
    let stroke = (metrics.dpr * 1.5).round().max(1.0);

    match cursor.style {
        CursorStyle::Block => {
            out.push(solid_rect(x, y, w, h, cursor.color));
        }
        CursorStyle::Bar => {
            let bar_w = (2.0 * metrics.dpr).round().max(2.0);
            out.push(solid_rect(x, y, bar_w, h, cursor.color));
        }
        CursorStyle::Underline => {
            let ul_h = (2.0 * metrics.dpr).round().max(2.0);
            out.push(solid_rect(x, y + h - ul_h, w, ul_h, cursor.color));
        }
        CursorStyle::Hollow => {
            out.push(styled_rect(
                [x, y, w, h],
                cursor.color,
                [RECT_KIND_HOLLOW, stroke, 0.0, 0.0],
            ));
        }
    }
}

fn resolve_cell_colors(cell: &RenderCell, theme: &ThemePalette) -> (Rgba, Rgba) {
    let (mut fg, bg) = if cell.flags.contains(CellFlags::INVERSE) {
        (cell.bg, cell.fg)
    } else {
        (cell.fg, cell.bg)
    };
    if cell.flags.contains(CellFlags::SELECTED)
        && let Some(sel_fg) = theme.selection_fg
    {
        fg = sel_fg;
    }
    if cell.flags.contains(CellFlags::DIM) {
        fg = fg.with_alpha_scale(0.62);
    }
    (fg, bg)
}

fn validate_font(font: &FontConfig) -> Result<(), RenderError> {
    if !font.size_pt.is_finite()
        || font.size_pt <= 0.0
        || !font.line_height.is_finite()
        || font.line_height <= 0.0
        || !font.dpr.is_finite()
        || font.dpr <= 0.0
    {
        return Err(RenderError::InvalidFont {
            size_pt: font.size_pt,
            line_height: font.line_height,
            dpr: font.dpr,
        });
    }
    Ok(())
}

fn resolve_font_family(font_system: &FontSystem, requested: &str) -> Option<String> {
    let db = font_system.db();
    let candidates = [
        requested,
        "JetBrains Mono",
        "SF Mono",
        "Menlo",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Courier New",
    ];
    for name in candidates {
        if name.is_empty() {
            continue;
        }
        let query = cosmic_text::fontdb::Query {
            families: &[Family::Name(name)],
            ..Default::default()
        };
        if db.query(&query).is_some() {
            return Some(name.to_owned());
        }
    }
    None
}

fn measure_metrics(
    font_system: &mut FontSystem,
    font: &FontConfig,
    resolved_family: Option<&str>,
) -> CellMetrics {
    let font_size_px = (font.size_pt * font.dpr).max(1.0);
    let cell_height_px = (font_size_px * font.line_height).round().max(1.0);
    let family = match resolved_family {
        Some(name) => Family::Name(name),
        None => Family::Monospace,
    };
    let attrs = Attrs::new()
        .family(family)
        .weight(Weight(font.weight.clamp(100, 900)));

    let mut buf = Buffer::new(font_system, Metrics::new(font_size_px, cell_height_px));
    buf.set_wrap(Wrap::None);
    buf.set_text("M", &attrs, Shaping::Advanced, None);
    buf.shape_until_scroll(font_system, false);

    let mut advance = (font_size_px * 0.6).round();
    let mut baseline = (cell_height_px * 0.78).round();
    if let Some(run) = buf.layout_runs().next() {
        if let Some(first) = run.glyphs.first()
            && first.w.is_finite()
            && first.w > 0.0
        {
            advance = first.w;
        }
        if run.line_y.is_finite() && run.line_y > 0.0 {
            baseline = run.line_y.clamp(cell_height_px * 0.60, cell_height_px * 0.90);
        }
    }

    let cell_width_px = (advance + font.letter_spacing * font.dpr)
        .round()
        .max(1.0);
    let underline_thickness_px = (font.dpr * 1.0).round().max(1.0);
    let underline_offset_px = (baseline + (2.0 * font.dpr).round())
        .min(cell_height_px - underline_thickness_px);
    let strikethrough_offset_px = (baseline - font_size_px * 0.30).round().max(1.0);

    CellMetrics {
        cell_width_px,
        cell_height_px,
        baseline_px: baseline.round(),
        underline_offset_px,
        underline_thickness_px,
        strikethrough_offset_px,
        dpr: font.dpr,
    }
}

fn lookup_cell_for_byte(map: &[(usize, u16, Rgba)], byte_offset: usize) -> (u16, Rgba) {
    let idx = map.partition_point(|(b, _, _)| *b <= byte_offset);
    if let Some((_, col, fg)) = idx.checked_sub(1).and_then(|i| map.get(i)) {
        return (*col, *fg);
    }
    map.first()
        .map(|(_, col, fg)| (*col, *fg))
        .unwrap_or((0, Rgba::WHITE))
}

fn is_box_or_block_char(ch: char) -> bool {
    matches!(ch, '\u{2500}'..='\u{259F}')
}

fn cell_has_rtl(cell: &RenderCell) -> bool {
    let mut buf = [0u8; 4];
    cell.text.as_str(&mut buf).chars().any(is_rtl_char)
}

fn is_rtl_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{0590}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}'
    )
}

fn cell_looks_wide(cell: &RenderCell) -> bool {
    let mut buf = [0u8; 4];
    let s = cell.text.as_str(&mut buf);
    s.chars().any(is_emoji_or_wide)
}

fn is_emoji_or_wide(ch: char) -> bool {
    matches!(
        ch,
        '\u{1100}'..='\u{115F}'
            | '\u{2E80}'..='\u{303E}'
            | '\u{3040}'..='\u{A4CF}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FE10}'..='\u{FE6F}'
            | '\u{FF00}'..='\u{FF60}'
            | '\u{FFE0}'..='\u{FFE6}'
            | '\u{1F300}'..='\u{1FAFF}'
            | '\u{20000}'..='\u{3FFFD}'
    )
}
