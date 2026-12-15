//! `FrameBridge`: converts `ghostty_vt::RenderState` + Kitty graphics + Turn gutter marks
//! into `gpu_renderer::FrameSnapshot` with minimal allocations and accurate `row_id` dirty tracking.

use std::hash::{Hash, Hasher};

use ghostty_vt::{
    CellRef as VtCellRef, CursorStyle as VtCursorStyle, Dirty, ImageFormat as VtImageFormat,
    ImageLayer as VtImageLayer, RenderState, Rgb as VtRgb, StyleColor, UnderlineStyle, Wide,
};
use gpu_renderer::{
    CellFlags, CellMetrics, CellText, CursorState, CursorStyle, FrameSnapshot, KittyImage,
    KittyPlacement, RenderCell, RenderRow, Rgba as RenderRgba, ThemePalette as RenderThemePalette,
    TurnGutterMark,
};
use gpu_terminal_host::contract::{Rgba as HostRgba, Screen, ThemePalette as HostThemePalette};
use rustc_hash::{FxHashMap, FxHasher};

use crate::EngineError;
use crate::backend::GhosttyBackend;

mod fold;

/// Default dark theme palette matching `gpu-renderer`'s Catppuccin-inspired default.
#[must_use]
pub fn default_theme_palette() -> HostThemePalette {
    let rt = RenderThemePalette::default();
    let mut ansi = [HostRgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    }; 16];
    for (dst, src) in ansi.iter_mut().zip(rt.ansi.iter()) {
        *dst = from_renderer_rgba(*src);
    }
    HostThemePalette {
        fg: from_renderer_rgba(rt.fg),
        bg: from_renderer_rgba(rt.bg),
        cursor: from_renderer_rgba(rt.cursor),
        selection_bg: from_renderer_rgba(rt.selection_bg),
        selection_fg: rt.selection_fg.map(from_renderer_rgba),
        ansi,
    }
}

/// Convert `gpu_terminal_host::contract::Rgba` to `gpu_renderer::Rgba`.
#[must_use]
pub const fn to_renderer_rgba(c: HostRgba) -> RenderRgba {
    RenderRgba::new(c.r, c.g, c.b, c.a)
}

/// Convert `gpu_renderer::Rgba` to `gpu_terminal_host::contract::Rgba`.
#[must_use]
pub const fn from_renderer_rgba(c: RenderRgba) -> HostRgba {
    HostRgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

/// Convert `gpu_terminal_host::contract::ThemePalette` to `gpu_renderer::ThemePalette`.
#[must_use]
pub fn to_renderer_theme(theme: &HostThemePalette) -> RenderThemePalette {
    let mut ansi = [RenderRgba::BLACK; 16];
    for (dst, src) in ansi.iter_mut().zip(theme.ansi.iter()) {
        *dst = to_renderer_rgba(*src);
    }
    RenderThemePalette {
        fg: to_renderer_rgba(theme.fg),
        bg: to_renderer_rgba(theme.bg),
        cursor: to_renderer_rgba(theme.cursor),
        selection_bg: to_renderer_rgba(theme.selection_bg),
        selection_fg: theme.selection_fg.map(to_renderer_rgba),
        ansi,
    }
}

const fn vt_rgb_to_rgba(c: VtRgb) -> RenderRgba {
    RenderRgba::rgb(c.r, c.g, c.b)
}

struct CachedKittyRgba {
    generation: u64,
    image: KittyImage,
}

/// Bridges `ghostty_vt::RenderState` to `gpu_renderer::FrameSnapshot` while preserving
/// real `RowId`s and per-row content fingerprints so `gpu-renderer`'s dirty-row cache skips
/// reshaping unchanged rows even when `libghostty-vt` reports `Dirty::Full`.
pub struct FrameBridge {
    render_state: RenderState,
    snapshot: FrameSnapshot,
    prev_row_ids: Vec<[u64; 2]>,
    prev_row_hashes: Vec<u64>,
    prev_cols: u16,
    prev_rows: u16,
    kitty_cache: FxHashMap<u32, CachedKittyRgba>,
    has_synced: bool,
    prev_had_folds: bool,
}

impl FrameBridge {
    /// Allocate a fresh `FrameBridge` backed by a reusable `ghostty_vt::RenderState`.
    pub fn new() -> Result<Self, EngineError> {
        Ok(Self {
            render_state: RenderState::new()?,
            snapshot: FrameSnapshot::default(),
            prev_row_ids: Vec::new(),
            prev_row_hashes: Vec::new(),
            prev_cols: 0,
            prev_rows: 0,
            kitty_cache: FxHashMap::default(),
            has_synced: false,
            prev_had_folds: false,
        })
    }

    /// Borrow the most recently built `FrameSnapshot`.
    #[must_use]
    pub fn snapshot(&self) -> &FrameSnapshot {
        &self.snapshot
    }

    /// Force the next `sync` to treat all rows as dirty (for example after surface re-attach).
    pub fn invalidate(&mut self) {
        self.prev_row_ids.clear();
        self.prev_row_hashes.clear();
        self.has_synced = false;
    }

    /// Pull the latest terminal state into the reusable `FrameSnapshot` and return a borrow.
    pub fn sync(
        &mut self,
        backend: &mut GhosttyBackend,
        cell_metrics: CellMetrics,
    ) -> Result<&FrameSnapshot, EngineError> {
        if backend.has_folded_turns() {
            return self.sync_folded(backend, cell_metrics);
        }

        let leaving_fold_mode = self.prev_had_folds;
        self.prev_had_folds = false;

        self.render_state.update(backend.terminal())?;

        let cols = backend.terminal().cols()?;
        let rows = backend.terminal().rows()?;
        let render_theme = to_renderer_theme(backend.theme());
        let dims_changed = !self.has_synced
            || leaving_fold_mode
            || self.prev_cols != cols
            || self.prev_rows != rows;

        // Fast path: when libghostty-vt reports nothing changed and dimensions are unchanged,
        // skip reading all cells while keeping cursor focus, theme, and turn gutter marks fresh.
        if !dims_changed && self.render_state.dirty() == Dirty::False {
            for row in &mut self.snapshot.rows_data {
                row.dirty = false;
            }
            self.snapshot.dirty = false;
            self.snapshot.theme = render_theme.clone();
            self.sync_gutter_marks(backend, rows, &render_theme);
            if !backend.is_focused() && self.snapshot.cursor.style == CursorStyle::Block {
                self.snapshot.cursor.style = CursorStyle::Hollow;
            }
            return Ok(&self.snapshot);
        }

        let vt_colors = self.render_state.colors()?;
        let vt_cursor = self.render_state.cursor()?;
        let vt_images = self.render_state.images()?;

        let row_count = usize::from(rows);

        if self.snapshot.rows_data.len() != row_count {
            self.snapshot
                .rows_data
                .resize_with(row_count, || RenderRow {
                    row_id: [0, 0],
                    dirty: true,
                    cells: Vec::with_capacity(usize::from(cols)),
                });
        }
        if self.prev_row_ids.len() != row_count {
            self.prev_row_ids.resize(row_count, [0, 0]);
            self.prev_row_hashes.resize(row_count, 0);
        }

        let default_fg = render_theme.fg;
        let default_bg = render_theme.bg;
        let col_count = usize::from(cols);

        let mut seen_rows = 0usize;
        let rows_data = &mut self.snapshot.rows_data;
        let prev_row_ids = &mut self.prev_row_ids;
        let prev_row_hashes = &mut self.prev_row_hashes;
        let palette = &vt_colors.palette;

        self.render_state.visit_rows(|meta, cell_iter| {
            if meta.viewport_y < 0 {
                return;
            }
            let Ok(row_idx) = usize::try_from(meta.viewport_y) else {
                return;
            };
            if row_idx >= row_count {
                return;
            }
            let Some(dst_row) = rows_data.get_mut(row_idx) else {
                return;
            };

            let raw_id = meta.id.bits();
            // Fast path: when libghostty-vt reports this row is clean and its RowId matches
            // our cached row at this viewport index, skip streaming all cells across FFI.
            if !dims_changed
                && !meta.dirty
                && !meta.id.is_none()
                && prev_row_ids.get(row_idx).copied() == Some(raw_id)
            {
                dst_row.row_id = raw_id;
                dst_row.dirty = false;
                seen_rows = seen_rows.max(row_idx.saturating_add(1));
                return;
            }

            dst_row.cells.clear();
            if dst_row.cells.capacity() < col_count {
                dst_row
                    .cells
                    .reserve(col_count.saturating_sub(dst_row.cells.capacity()));
            }

            let mut hasher = FxHasher::default();
            cell_iter.for_each_cell(|vt_cell| {
                if dst_row.cells.len() >= col_count {
                    return;
                }
                let cell =
                    convert_cell_ref(vt_cell, default_fg, default_bg, palette, &render_theme);
                cell.hash(&mut hasher);
                dst_row.cells.push(cell);
            });

            while dst_row.cells.len() < col_count {
                let blank = RenderCell::blank(default_fg, default_bg);
                blank.hash(&mut hasher);
                dst_row.cells.push(blank);
            }

            let row_hash = hasher.finish();
            let raw_id = meta.id.bits();
            let effective_row_id = if meta.id.is_none() {
                [(row_idx as u64).saturating_add(1), row_hash | 1]
            } else {
                raw_id
            };

            let prev_id = prev_row_ids.get(row_idx).copied();
            let prev_hash = prev_row_hashes.get(row_idx).copied();
            let unchanged =
                !dims_changed && prev_id == Some(effective_row_id) && prev_hash == Some(row_hash);

            dst_row.row_id = effective_row_id;
            dst_row.dirty = !unchanged;

            if let Some(slot) = prev_row_ids.get_mut(row_idx) {
                *slot = effective_row_id;
            }
            if let Some(slot) = prev_row_hashes.get_mut(row_idx) {
                *slot = row_hash;
            }
            seen_rows = seen_rows.max(row_idx.saturating_add(1));
        })?;
        self.render_state.clean()?;

        // Fill any trailing viewport rows not emitted by the iterator with blanks.
        for row_idx in seen_rows..row_count {
            if let Some(dst_row) = self.snapshot.rows_data.get_mut(row_idx) {
                dst_row.cells.clear();
                dst_row.cells.resize_with(usize::from(cols), || {
                    RenderCell::blank(default_fg, default_bg)
                });
                let fallback_id = [(row_idx as u64).saturating_add(1), 0];
                let unchanged = !dims_changed
                    && self.prev_row_ids.get(row_idx).copied() == Some(fallback_id)
                    && self.prev_row_hashes.get(row_idx).copied() == Some(0);
                dst_row.row_id = fallback_id;
                dst_row.dirty = !unchanged;
                if let Some(slot) = self.prev_row_ids.get_mut(row_idx) {
                    *slot = fallback_id;
                }
                if let Some(slot) = self.prev_row_hashes.get_mut(row_idx) {
                    *slot = 0;
                }
            }
        }

        // Cursor state (render hollow block when unfocused for crisp focus feedback).
        let focused = backend.is_focused();
        self.snapshot.cursor = match vt_cursor {
            Some(c) => {
                let mut style = match c.style {
                    VtCursorStyle::Block => CursorStyle::Block,
                    VtCursorStyle::Bar => CursorStyle::Bar,
                    VtCursorStyle::Underline => CursorStyle::Underline,
                    VtCursorStyle::BlockHollow => CursorStyle::Hollow,
                };
                if !focused && style == CursorStyle::Block {
                    style = CursorStyle::Hollow;
                }
                let color = vt_colors
                    .cursor
                    .map(vt_rgb_to_rgba)
                    .unwrap_or(render_theme.cursor);
                CursorState {
                    col: c.x,
                    row: c.y,
                    style,
                    visible: c.visible,
                    color,
                }
            }
            None => CursorState {
                col: 0,
                row: 0,
                style: CursorStyle::Block,
                visible: false,
                color: render_theme.cursor,
            },
        };

        // Turn gutter marks from OSC 133 TurnTracker intersected with viewport.
        self.sync_gutter_marks(backend, rows, &render_theme);

        // Kitty graphics images & placements.
        self.sync_kitty_graphics(backend, &vt_images, cell_metrics)?;

        self.snapshot.cols = cols;
        self.snapshot.rows = rows;
        // Never blindly force-all on libghostty-vt's `Dirty::Full`: individual `row.dirty`
        // flags and `row_id`s already reflect exact row changes, while `gpu-renderer` handles
        // theme, font, column-count, and atlas invalidation itself.
        self.snapshot.dirty = dims_changed;
        self.snapshot.theme = render_theme;

        self.prev_cols = cols;
        self.prev_rows = rows;
        self.has_synced = true;

        Ok(&self.snapshot)
    }

    fn sync_gutter_marks(
        &mut self,
        backend: &GhosttyBackend,
        rows: u16,
        theme: &RenderThemePalette,
    ) {
        self.snapshot.gutter_marks.clear();
        let turns = backend.turns();
        if turns.is_empty() || rows == 0 {
            return;
        }
        let vp_top = backend.viewport_y();
        let vp_end = vp_top.saturating_add(usize::from(rows)).saturating_sub(1);
        let selected_range = backend.selected_turn_range();

        let color_ok = theme
            .ansi
            .get(2)
            .copied()
            .unwrap_or(RenderRgba::rgb(166, 227, 161));
        let color_err = theme
            .ansi
            .get(1)
            .copied()
            .unwrap_or(RenderRgba::rgb(243, 139, 168));
        let color_run = theme
            .ansi
            .get(4)
            .copied()
            .unwrap_or(RenderRgba::rgb(137, 180, 250));

        for turn in &turns {
            if turn.last < vp_top || turn.first > vp_end {
                continue;
            }
            let clamped_first = turn.first.max(vp_top).saturating_sub(vp_top);
            let clamped_last = turn.last.min(vp_end).saturating_sub(vp_top);
            let start_row = u16::try_from(clamped_first).unwrap_or(u16::MAX);
            let end_row = u16::try_from(clamped_last).unwrap_or(u16::MAX);
            let color = match turn.exit {
                Some(0) => color_ok,
                Some(_) => color_err,
                None => color_run,
            };
            let selected = selected_range
                .is_some_and(|sel| turn.first <= sel.last_row && turn.last >= sel.first_row);
            self.snapshot.gutter_marks.push(TurnGutterMark {
                start_row,
                end_row,
                color,
                selected,
            });
        }
    }

    fn sync_kitty_graphics(
        &mut self,
        backend: &mut GhosttyBackend,
        vt_images: &[ghostty_vt::ImagePlacement],
        cell_metrics: CellMetrics,
    ) -> Result<(), EngineError> {
        self.snapshot.images.clear();
        self.snapshot.placements.clear();

        if vt_images.is_empty() {
            self.kitty_cache.clear();
            return Ok(());
        }

        let Some(graphics) = backend.terminal_mut().kitty_graphics()? else {
            self.kitty_cache.clear();
            return Ok(());
        };

        let mut needed_ids = Vec::with_capacity(vt_images.len());
        let cell_w = cell_metrics.cell_width_px.max(1.0);
        let cell_h = cell_metrics.cell_height_px.max(1.0);

        for p in vt_images {
            if p.viewport_col < 0 || p.viewport_row < 0 {
                continue;
            }
            let Ok(col) = u16::try_from(p.viewport_col) else {
                continue;
            };
            let Ok(row) = u16::try_from(p.viewport_row) else {
                continue;
            };

            let cols = if p.grid_cols > 0 {
                u16::try_from(p.grid_cols).unwrap_or(u16::MAX)
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let est = ((p.pixel_width as f32) / cell_w).ceil().max(1.0) as u16;
                est
            };
            let rows = if p.grid_rows > 0 {
                u16::try_from(p.grid_rows).unwrap_or(u16::MAX)
            } else {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let est = ((p.pixel_height as f32) / cell_h).ceil().max(1.0) as u16;
                est
            };

            let z_index = match p.layer {
                VtImageLayer::BelowBackground | VtImageLayer::BelowText => {
                    if p.z < 0 {
                        p.z
                    } else {
                        -1
                    }
                }
                VtImageLayer::AboveText => p.z.max(0),
            };

            let src_rect = if p.source_width > 0 && p.source_height > 0 {
                Some([p.source_x, p.source_y, p.source_width, p.source_height])
            } else {
                None
            };

            if !needed_ids.contains(&p.image_id) {
                needed_ids.push(p.image_id);
            }

            self.snapshot.placements.push(KittyPlacement {
                image_id: p.image_id,
                col,
                row,
                cols,
                rows,
                z_index,
                src_rect,
            });
        }

        self.kitty_cache.retain(|id, _| needed_ids.contains(id));

        for id in needed_ids {
            let needs_refresh = match (self.kitty_cache.get(&id), graphics.image(id)) {
                (Some(cached), Some(img)) => cached.generation != img.generation,
                (None, Some(_)) => true,
                (_, None) => false,
            };
            if needs_refresh
                && let Some(img) = graphics.image(id)
                && let Some(pixels) = img.pixels
            {
                let rgba = convert_kitty_pixels(img.format, &pixels);
                self.kitty_cache.insert(
                    id,
                    CachedKittyRgba {
                        generation: img.generation,
                        image: KittyImage {
                            id: img.id,
                            width: img.width,
                            height: img.height,
                            rgba,
                        },
                    },
                );
            }
            if let Some(cached) = self.kitty_cache.get(&id) {
                self.snapshot.images.push(cached.image.clone());
            }
        }

        Ok(())
    }
}

fn convert_cell_ref(
    cell: VtCellRef<'_>,
    default_fg: RenderRgba,
    default_bg: RenderRgba,
    palette: &[VtRgb],
    theme: &RenderThemePalette,
) -> RenderCell {
    let fg = cell.fg.map(vt_rgb_to_rgba).unwrap_or(default_fg);
    let bg = cell.bg.map(vt_rgb_to_rgba).unwrap_or(default_bg);

    let mut flags = CellFlags::empty();
    if cell.style.bold {
        flags |= CellFlags::BOLD;
    }
    if cell.style.italic {
        flags |= CellFlags::ITALIC;
    }
    if cell.style.faint {
        flags |= CellFlags::DIM;
    }
    if cell.style.inverse {
        flags |= CellFlags::INVERSE;
    }
    if cell.style.strikethrough {
        flags |= CellFlags::STRIKETHROUGH;
    }
    if cell.selected {
        flags |= CellFlags::SELECTED;
    }
    match cell.style.underline {
        UnderlineStyle::None => {}
        UnderlineStyle::Single => flags |= CellFlags::UNDERLINE,
        UnderlineStyle::Double => flags |= CellFlags::DOUBLE_UNDERLINE,
        UnderlineStyle::Curly => flags |= CellFlags::CURLY_UNDERLINE,
        UnderlineStyle::Dotted => flags |= CellFlags::DOTTED_UNDERLINE,
        UnderlineStyle::Dashed => flags |= CellFlags::DASHED_UNDERLINE,
    }
    match cell.wide {
        Wide::Narrow => {}
        Wide::Wide => flags |= CellFlags::WIDE,
        Wide::SpacerTail | Wide::SpacerHead => flags |= CellFlags::WIDE_SPACER,
    }

    let underline_color = cell.style.underline_color.map(|sc| match sc {
        StyleColor::Rgb(rgb) => vt_rgb_to_rgba(rgb),
        StyleColor::Palette(idx) => {
            if let Some(rgb) = palette.get(usize::from(idx)) {
                vt_rgb_to_rgba(*rgb)
            } else if let Some(ansi) = theme.ansi.get(usize::from(idx)) {
                *ansi
            } else {
                fg
            }
        }
    });

    let text = if cell.style.invisible || matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
        CellText::Empty
    } else {
        CellText::from_grapheme(cell.text)
    };

    RenderCell {
        text,
        fg,
        bg,
        underline_color,
        flags,
    }
}

fn convert_kitty_pixels(format: VtImageFormat, pixels: &[u8]) -> Vec<u8> {
    match format {
        VtImageFormat::Rgba => pixels.to_vec(),
        VtImageFormat::Rgb => {
            let (chunks, _) = pixels.as_chunks::<3>();
            let mut out = Vec::with_capacity(chunks.len().saturating_mul(4));
            for &[r, g, b] in chunks {
                out.extend_from_slice(&[r, g, b, 255]);
            }
            out
        }
        VtImageFormat::GrayAlpha => {
            let (chunks, _) = pixels.as_chunks::<2>();
            let mut out = Vec::with_capacity(chunks.len().saturating_mul(4));
            for &[g, a] in chunks {
                out.extend_from_slice(&[g, g, g, a]);
            }
            out
        }
        VtImageFormat::Gray => {
            let mut out = Vec::with_capacity(pixels.len().saturating_mul(4));
            for &g in pixels {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
    }
}
