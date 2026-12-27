use cosmic_text::{
    Attrs, Buffer, CacheKey, CacheKeyFlags, Family, FeatureTag, FontFeatures, FontSystem, Metrics,
    Shaping, Style, Weight, Wrap,
};
use rustc_hash::FxHashMap;

use crate::atlas::{CachedGlyph, GlyphAtlas, GlyphInstance, glyph_instance};
use crate::box_drawing::{draws_as_geometry, emit_geometric_cell};
use crate::error::RenderError;
use crate::font::{
    ResolvedFamily, face_weight, measure_metrics, resolve_font_family, validate_font,
};
use crate::gpu::Fonts;
use crate::ligatures::joined_cells;
use crate::row_paint::{emit_cell_decorations, emit_row_backgrounds, resolve_cell_colors};
use crate::types::{CellFlags, CellMetrics, FontConfig, RenderCell, RenderRow, Rgba, ThemePalette};

#[derive(Clone, Debug, Default)]
pub struct CachedRow {
    pub row_id: [u64; 2],
    pub row_index: u16,
    pub bg_rects: Vec<crate::box_drawing::RectInstance>,
    pub fg_rects: Vec<crate::box_drawing::RectInstance>,
    pub glyphs: Vec<GlyphInstance>,
}

impl CachedRow {
    pub fn shift_to_row(&mut self, next_row_index: u16, cell_height_px: f32) {
        if self.row_index == next_row_index {
            return;
        }
        let dy = (f32::from(next_row_index) - f32::from(self.row_index)) * cell_height_px;
        for rect in &mut self.bg_rects {
            rect[1] += dy;
        }
        for rect in &mut self.fg_rects {
            rect[1] += dy;
        }
        for glyph in &mut self.glyphs {
            glyph[1] += dy;
        }
        self.row_index = next_row_index;
    }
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunKey {
    text: String,
    style: FaceStyle,
    joined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct FaceStyle {
    bold: bool,
    italic: bool,
}

impl FaceStyle {
    fn of(flags: CellFlags) -> Self {
        Self {
            bold: flags.contains(CellFlags::BOLD),
            italic: flags.contains(CellFlags::ITALIC),
        }
    }

    fn index(self) -> usize {
        (usize::from(self.bold) << 1) | usize::from(self.italic)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunKind {
    /// One string of `ligatures.rs`, drawn whole.
    Joined,
    Separate,
    RightToLeft,
}

const MAX_SHAPED_RUN_CACHE: usize = 1024;

pub struct RowShaper {
    fonts: Fonts,
    font_config: FontConfig,
    family: ResolvedFamily,
    weights: [Weight; 4],
    metrics: CellMetrics,
    shape_buffer: Buffer,
    run_text: String,
    run_byte_cols: Vec<(usize, u16, Rgba)>,
    ascii_keys: [[Option<Option<CacheKey>>; 94]; 4],
    run_cache: FxHashMap<RunKey, CachedShapedRun>,
}

impl RowShaper {
    pub fn new(fonts: Fonts, font: FontConfig) -> Result<Self, RenderError> {
        validate_font(&font)?;
        let mut font_system = fonts.lock();
        let family = resolve_font_family(font_system.db(), &font.family);
        let weights = style_weights(&mut font_system, &family.name, font.weight);
        let metrics = measure_metrics(&mut font_system, &font, &family.name);
        let font_size_px = (font.size_pt * font.dpr).max(1.0);
        let shape_buffer = Buffer::new(
            &mut font_system,
            Metrics::new(font_size_px, metrics.cell_height_px),
        );
        drop(font_system);

        Ok(Self {
            fonts,
            font_config: font,
            family,
            weights,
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

    #[must_use]
    pub fn missing_families(&self) -> &[String] {
        &self.family.missing
    }

    pub fn set_font(&mut self, font: FontConfig) -> Result<(), RenderError> {
        validate_font(&font)?;
        let mut font_system = self.fonts.lock();
        let family = resolve_font_family(font_system.db(), &font.family);
        let weights = style_weights(&mut font_system, &family.name, font.weight);
        let metrics = measure_metrics(&mut font_system, &font, &family.name);
        font_system.shape_run_cache.trim(0);
        drop(font_system);
        let font_size_px = (font.size_pt * font.dpr).max(1.0);
        self.shape_buffer
            .set_metrics(Metrics::new(font_size_px, metrics.cell_height_px));
        self.font_config = font;
        self.family = family;
        self.weights = weights;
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
        out.row_index = row_index;
        out.bg_rects.clear();
        out.fg_rects.clear();
        out.glyphs.clear();

        let cell_w = self.metrics.cell_width_px;
        let cell_h = self.metrics.cell_height_px;
        let y_px = f32::from(row_index) * cell_h;
        let limit = usize::from(cols).min(row.cells.len());

        emit_row_backgrounds(y_px, row, limit, theme, self.metrics, &mut out.bg_rects);

        for col_idx in 0..limit {
            let Some(cell) = row.cells.get(col_idx) else {
                break;
            };
            if cell.flags.contains(CellFlags::WIDE_SPACER) {
                continue;
            }
            let col_u16 = u16::try_from(col_idx).unwrap_or(u16::MAX);
            let x_px = f32::from(col_u16) * cell_w;
            let span_cols: u16 = if cell.flags.contains(CellFlags::WIDE) {
                2
            } else {
                1
            };
            let span_w = f32::from(span_cols) * cell_w;
            let (fg, _bg) = resolve_cell_colors(cell, theme);
            emit_cell_decorations(
                x_px,
                y_px,
                span_w,
                cell,
                fg,
                self.metrics,
                &mut out.fg_rects,
            );
        }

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

            let span_cols: u16 = if cell.flags.contains(CellFlags::WIDE) {
                2
            } else {
                1
            };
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

            if cell.text.is_blank() {
                col_idx += 1;
                continue;
            }

            if cell.flags.contains(CellFlags::WIDE) {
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

            let mut has_rtl = cell_has_rtl(cell);
            let joined = joined_cells(row.cells.get(col_idx..limit).unwrap_or(&[]));
            if joined > 1 {
                let run_slice = row.cells.get(col_idx..col_idx + joined).unwrap_or(&[]);
                self.shape_text_run(
                    run_slice,
                    col_u16,
                    y_px,
                    RunKind::Joined,
                    theme,
                    device,
                    queue,
                    atlas,
                    &mut out.glyphs,
                )?;
                col_idx += joined;
                continue;
            }

            let run_style = FaceStyle::of(cell.flags);
            let run_start_col = col_u16;
            let mut run_end_idx = col_idx + 1;

            while run_end_idx < limit {
                let Some(c) = row.cells.get(run_end_idx) else {
                    break;
                };
                if c.flags.contains(CellFlags::WIDE) || c.flags.contains(CellFlags::WIDE_SPACER) {
                    break;
                }
                if FaceStyle::of(c.flags) != run_style {
                    break;
                }
                if !has_rtl && joined_cells(row.cells.get(run_end_idx..limit).unwrap_or(&[])) > 1 {
                    break;
                }
                if let Some(ch) = c.text.single_char()
                    && draws_as_geometry(ch)
                {
                    break;
                }
                if c.text.is_blank() {
                    let keep_rtl_space =
                        has_rtl && row.cells.get(run_end_idx + 1).is_some_and(cell_has_rtl);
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
                if has_rtl {
                    RunKind::RightToLeft
                } else {
                    RunKind::Separate
                },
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
        let attrs = build_attrs(&self.family.name, self.weights, FaceStyle::of(cell.flags));
        self.shape_buffer.set_wrap(Wrap::None);
        self.shape_buffer
            .set_text(text, &attrs, Shaping::Advanced, None);
        self.shape_buffer
            .shape_until_scroll(&mut self.fonts.lock(), false);

        let cell_h = self.metrics.cell_height_px;
        let baseline_y = y_px + self.metrics.baseline_px;
        let fg_arr = fg.to_f32_array();

        for run in self.shape_buffer.layout_runs() {
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                let cached =
                    atlas.get_or_rasterize(device, queue, &self.fonts, physical.cache_key)?;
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
                            x_px + self.metrics.glyph_left_px + (left as f32)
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
        kind: RunKind,
        theme: &ThemePalette,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut Vec<GlyphInstance>,
    ) -> Result<(), RenderError> {
        let Some(style) = cells.first().map(|cell| FaceStyle::of(cell.flags)) else {
            return Ok(());
        };
        let has_rtl = kind == RunKind::RightToLeft;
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

        if kind == RunKind::Separate && self.run_text.bytes().all(|b| b.is_ascii_graphic()) {
            return self.emit_ascii_fast_run(
                cells,
                run_start_col,
                y_px,
                style,
                theme,
                device,
                queue,
                atlas,
                out,
            );
        }

        let cache_key = RunKey {
            text: self.run_text.clone(),
            style,
            joined: kind == RunKind::Joined,
        };
        let shaped = if let Some(hit) = self.run_cache.get(&cache_key) {
            hit.clone()
        } else {
            let mut attrs = build_attrs(&self.family.name, self.weights, style);
            if kind == RunKind::Separate {
                attrs = attrs.font_features(separate_letters());
            }
            self.shape_buffer.set_wrap(Wrap::None);
            self.shape_buffer
                .set_text(&self.run_text, &attrs, Shaping::Advanced, None);
            self.shape_buffer
                .shape_until_scroll(&mut self.fonts.lock(), false);

            let mut line_w = 0.0f32;
            let mut glyphs = Vec::new();
            for layout_run in self.shape_buffer.layout_runs() {
                line_w = line_w.max(layout_run.line_w);
                let mut cell_start = None;
                let mut cell_x = 0.0f32;
                for glyph in layout_run.glyphs {
                    if kind == RunKind::Separate && cell_start != Some(glyph.start) {
                        cell_start = Some(glyph.start);
                        cell_x = glyph.x;
                    }
                    let physical = glyph.physical((-cell_x, 0.0), 1.0);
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
                self.fonts.lock().shape_run_cache.trim(0);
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

        for glyph in &shaped.glyphs {
            let (cell_col, fg) = lookup_cell_for_byte(&self.run_byte_cols, glyph.start);
            let fg_arr = fg.to_f32_array();
            let left_px = self.metrics.glyph_left_px;
            let draw_origin_x = match kind {
                RunKind::Joined => run_origin_x + left_px,
                RunKind::Separate => f32::from(cell_col) * cell_w + left_px,
                RunKind::RightToLeft => {
                    run_origin_x + rtl_x_offset + glyph.x * rtl_x_scale - glyph.x.trunc()
                }
            };

            let cached = atlas.get_or_rasterize(device, queue, &self.fonts, glyph.cache_key)?;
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
                    let cell_x = if has_rtl {
                        run_origin_x + rtl_x_offset + glyph.x * rtl_x_scale
                    } else {
                        f32::from(cell_col) * cell_w
                    };
                    let gx = cell_x + ((cell_w - draw_w) * 0.5).floor();
                    let gy = y_px + ((cell_h - draw_h) * 0.5).floor();
                    out.push(glyph_instance(
                        gx, gy, draw_w, draw_h, u0, v0, u1, v1, fg_arr, true,
                    ));
                } else {
                    let gx = (draw_origin_x + (glyph.phys_x as f32) + (left as f32)).round();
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
        style: FaceStyle,
        theme: &ThemePalette,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &mut GlyphAtlas,
        out: &mut Vec<GlyphInstance>,
    ) -> Result<(), RenderError> {
        let style_idx = style.index();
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
                    let resolved = self.resolve_ascii_cache_key(ch, style);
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

            let cached = atlas.get_or_rasterize(device, queue, &self.fonts, key)?;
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
                let gx =
                    (f32::from(col) * cell_w + self.metrics.glyph_left_px + (left as f32)).round();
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
        style: FaceStyle,
    ) -> Option<cosmic_text::CacheKey> {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let attrs = build_attrs(&self.family.name, self.weights, style);
        self.shape_buffer.set_wrap(Wrap::None);
        self.shape_buffer.set_text(s, &attrs, Shaping::Basic, None);
        self.shape_buffer
            .shape_until_scroll(&mut self.fonts.lock(), false);
        for run in self.shape_buffer.layout_runs() {
            if let Some(glyph) = run.glyphs.first() {
                return Some(glyph.physical((0.0, 0.0), 1.0).cache_key);
            }
        }
        None
    }
}

/// The page sets no `fontWeightBold`, so xterm.js draws bold text at CSS `bold`.
const BOLD: u16 = 700;

fn style_weights(font_system: &mut FontSystem, family: &str, base: u16) -> [Weight; 4] {
    [(base, false), (base, true), (BOLD, false), (BOLD, true)]
        .map(|(weight, italic)| face_weight(font_system, family, Weight(weight), italic))
}

fn build_attrs(family: &str, weights: [Weight; 4], style: FaceStyle) -> Attrs<'_> {
    let weight = weights
        .get(style.index())
        .copied()
        .unwrap_or(Weight::NORMAL);
    let slant = if style.italic {
        Style::Italic
    } else {
        Style::Normal
    };
    Attrs::new()
        .family(Family::Name(family))
        .weight(weight)
        .style(slant)
        .cache_key_flags(CacheKeyFlags::DISABLE_HINTING)
}

/// xterm.js draws each cell outside a joined string by itself, so no font joins its letters.
fn separate_letters() -> FontFeatures {
    let mut features = FontFeatures::new();
    for tag in [
        FeatureTag::CONTEXTUAL_ALTERNATES,
        FeatureTag::STANDARD_LIGATURES,
        FeatureTag::CONTEXTUAL_LIGATURES,
    ] {
        features.disable(tag);
    }
    features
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

#[cfg(test)]
impl RowShaper {
    pub(crate) fn has_cached_run(&self, text: &str) -> bool {
        self.run_cache.keys().any(|run| run.text == text)
    }
}
