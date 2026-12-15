//! Folded-turn frame projection: the folded-aware viewport sync that renders one crisp
//! summary bar per folded turn, captures the needed physical rows in minimal `RenderState`
//! windows, and projects cursor, gutter marks, and Kitty graphics into visual rows.

use std::hash::{Hash, Hasher};

use ghostty_vt::{CursorStyle as VtCursorStyle, Rgb as VtRgb, ScrollViewport};
use gpu_renderer::{
    CellFlags, CellMetrics, CursorState, CursorStyle, FrameSnapshot, RenderCell, RenderRow,
    Rgba as RenderRgba, ThemePalette as RenderThemePalette, TurnGutterMark,
};
use gpu_terminal_host::contract::Screen;
use rustc_hash::{FxHashMap, FxHasher};

use crate::EngineError;
use crate::backend::GhosttyBackend;
use crate::turns_ux::projection::{VisualRow, resolve_visual_viewport_top};

use super::{FrameBridge, convert_cell_ref, to_renderer_theme, vt_rgb_to_rgba};

impl FrameBridge {
    pub(super) fn sync_folded(
        &mut self,
        backend: &mut GhosttyBackend,
        cell_metrics: CellMetrics,
    ) -> Result<&FrameSnapshot, EngineError> {
        let entering_fold_mode = !self.prev_had_folds;
        self.prev_had_folds = true;

        let cols = backend.terminal().cols()?;
        let rows = backend.terminal().rows()?;
        let row_count = usize::from(rows);
        let col_count = usize::from(cols);
        let render_theme = to_renderer_theme(backend.theme());
        let default_fg = render_theme.fg;
        let default_bg = render_theme.bg;
        let dims_changed = !self.has_synced
            || entering_fold_mode
            || self.prev_cols != cols
            || self.prev_rows != rows;

        if self.snapshot.rows_data.len() != row_count {
            self.snapshot
                .rows_data
                .resize_with(row_count, || RenderRow {
                    row_id: [0, 0],
                    dirty: true,
                    cells: Vec::with_capacity(col_count),
                });
        }
        if self.prev_row_ids.len() != row_count {
            self.prev_row_ids.resize(row_count, [0, 0]);
            self.prev_row_hashes.resize(row_count, 0);
        }

        let projection = backend.visual_projection();
        let vis_vp_top = resolve_visual_viewport_top(
            &projection,
            backend.terminal(),
            row_count,
            backend.folded_scroll_offset(),
        );

        let mut visible_rows: Vec<Option<VisualRow>> = Vec::with_capacity(row_count);
        let mut needed_screen_rows: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
        for vis_idx in 0..row_count {
            let vrow = projection.row_at(vis_vp_top.saturating_add(vis_idx));
            if let Some(VisualRow::Screen { screen_row }) = &vrow {
                needed_screen_rows
                    .entry(*screen_row)
                    .or_default()
                    .push(vis_idx);
            }
            visible_rows.push(vrow);
        }

        let was_active = backend.terminal().viewport_active().unwrap_or(true);
        let saved_vp_y = backend.viewport_y();

        self.render_state.update(backend.terminal())?;
        let vt_colors = self.render_state.colors()?;
        let vt_cursor = self.render_state.cursor()?;
        let vt_images = self.render_state.images()?;
        let palette = &vt_colors.palette;

        let mut captured_vis_rows = vec![false; row_count];

        // 1. Capture any needed physical rows already inside the current viewport.
        self.capture_viewport_rows(
            saved_vp_y,
            row_count,
            col_count,
            dims_changed,
            default_fg,
            default_bg,
            palette,
            &render_theme,
            &needed_screen_rows,
            &mut captured_vis_rows,
        )?;

        // 2. Collect remaining uncaptured physical rows (typically pulled into view from scrollback
        //    above a folded turn) and fetch them in minimal RenderState windows.
        let mut missing_screen_rows: Vec<usize> = needed_screen_rows
            .iter()
            .filter_map(|(&screen_row, vis_indices)| {
                let any_missing = vis_indices
                    .iter()
                    .any(|&vi| !captured_vis_rows.get(vi).copied().unwrap_or(true));
                any_missing.then_some(screen_row)
            })
            .collect();
        missing_screen_rows.sort_unstable();

        if !missing_screen_rows.is_empty() && row_count > 0 {
            let mut cursor_idx = 0usize;
            while let Some(&win_start) = missing_screen_rows.get(cursor_idx) {
                let win_limit = win_start.saturating_add(row_count);
                let _ = backend
                    .terminal_mut()
                    .scroll_viewport(ScrollViewport::Row(win_start));
                self.render_state.update(backend.terminal())?;
                let actual_top = backend.viewport_y();
                self.capture_viewport_rows(
                    actual_top,
                    row_count,
                    col_count,
                    dims_changed,
                    default_fg,
                    default_bg,
                    palette,
                    &render_theme,
                    &needed_screen_rows,
                    &mut captured_vis_rows,
                )?;
                while missing_screen_rows
                    .get(cursor_idx)
                    .is_some_and(|&r| r < win_limit)
                {
                    cursor_idx = cursor_idx.saturating_add(1);
                }
            }

            // Restore exact terminal viewport state.
            if was_active {
                let _ = backend
                    .terminal_mut()
                    .scroll_viewport(ScrollViewport::Bottom);
            } else {
                let _ = backend
                    .terminal_mut()
                    .scroll_viewport(ScrollViewport::Row(saved_vp_y));
            }
            self.render_state.update(backend.terminal())?;
        }
        self.render_state.clean()?;

        // 3. Populate folded summary bars and any trailing blank rows.
        for (vis_idx, vrow) in visible_rows.iter().enumerate() {
            match vrow {
                Some(VisualRow::FoldedTurn {
                    turn_id,
                    output_lines,
                    command,
                    exit_code,
                    running,
                    ..
                }) => {
                    if let Some(dst_row) = self.snapshot.rows_data.get_mut(vis_idx) {
                        let row_hash = fill_folded_summary_row(
                            &mut dst_row.cells,
                            col_count,
                            command.as_deref(),
                            *output_lines,
                            *exit_code,
                            *running,
                            &render_theme,
                        );
                        let effective_id = [0xF01D_0000_0000_0000_u64 | *turn_id, row_hash | 1];
                        let unchanged = !dims_changed
                            && self.prev_row_ids.get(vis_idx).copied() == Some(effective_id)
                            && self.prev_row_hashes.get(vis_idx).copied() == Some(row_hash);
                        dst_row.row_id = effective_id;
                        dst_row.dirty = !unchanged;
                        if let Some(slot) = self.prev_row_ids.get_mut(vis_idx) {
                            *slot = effective_id;
                        }
                        if let Some(slot) = self.prev_row_hashes.get_mut(vis_idx) {
                            *slot = row_hash;
                        }
                    }
                }
                Some(VisualRow::Screen { .. })
                    if captured_vis_rows.get(vis_idx).copied().unwrap_or(false) => {}
                _ => {
                    if let Some(dst_row) = self.snapshot.rows_data.get_mut(vis_idx) {
                        dst_row.cells.clear();
                        dst_row
                            .cells
                            .resize_with(col_count, || RenderCell::blank(default_fg, default_bg));
                        let fallback_id = [(vis_idx as u64).saturating_add(1), 0];
                        let unchanged = !dims_changed
                            && self.prev_row_ids.get(vis_idx).copied() == Some(fallback_id)
                            && self.prev_row_hashes.get(vis_idx).copied() == Some(0);
                        dst_row.row_id = fallback_id;
                        dst_row.dirty = !unchanged;
                        if let Some(slot) = self.prev_row_ids.get_mut(vis_idx) {
                            *slot = fallback_id;
                        }
                        if let Some(slot) = self.prev_row_hashes.get_mut(vis_idx) {
                            *slot = 0;
                        }
                    }
                }
            }
        }

        // 4. Project cursor position onto the visual viewport.
        let focused = backend.is_focused();
        let (cursor_abs_row, cursor_col) = backend.cursor();
        let projected_cursor_row = visible_rows.iter().position(|v| {
            matches!(v, Some(VisualRow::Screen { screen_row }) if *screen_row == cursor_abs_row)
        });
        self.snapshot.cursor = match (vt_cursor, projected_cursor_row) {
            (Some(c), Some(vis_y)) => {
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
                    col: u16::try_from(cursor_col).unwrap_or(c.x),
                    row: u16::try_from(vis_y).unwrap_or(0),
                    style,
                    visible: c.visible,
                    color,
                }
            }
            (None, Some(vis_y)) => {
                let cur = backend.terminal().cursor().ok();
                let visible = cur.is_some_and(|c| c.visible);
                let style = if focused {
                    CursorStyle::Block
                } else {
                    CursorStyle::Hollow
                };
                CursorState {
                    col: u16::try_from(cursor_col).unwrap_or(0),
                    row: u16::try_from(vis_y).unwrap_or(0),
                    style,
                    visible,
                    color: render_theme.cursor,
                }
            }
            _ => CursorState {
                col: 0,
                row: 0,
                style: CursorStyle::Block,
                visible: false,
                color: render_theme.cursor,
            },
        };

        // 5. Project turn gutter marks into visual viewport coordinates.
        self.sync_folded_gutter_marks(backend, &projection, vis_vp_top, rows, &render_theme);

        // 6. Sync Kitty graphics placements (skipping placements belonging to hidden folded rows).
        self.sync_kitty_graphics(backend, &vt_images, cell_metrics)?;

        self.snapshot.cols = cols;
        self.snapshot.rows = rows;
        self.snapshot.dirty = dims_changed;
        self.snapshot.theme = render_theme;
        self.prev_cols = cols;
        self.prev_rows = rows;
        self.has_synced = true;

        Ok(&self.snapshot)
    }

    #[allow(clippy::too_many_arguments)]
    fn capture_viewport_rows(
        &mut self,
        actual_vp_top: usize,
        row_count: usize,
        col_count: usize,
        dims_changed: bool,
        default_fg: RenderRgba,
        default_bg: RenderRgba,
        palette: &[VtRgb],
        render_theme: &RenderThemePalette,
        needed_screen_rows: &FxHashMap<usize, Vec<usize>>,
        captured_vis_rows: &mut [bool],
    ) -> Result<(), EngineError> {
        let rows_data = &mut self.snapshot.rows_data;
        let prev_row_ids = &mut self.prev_row_ids;
        let prev_row_hashes = &mut self.prev_row_hashes;

        self.render_state.visit_rows(|meta, cell_iter| {
            if meta.viewport_y < 0 {
                return;
            }
            let Ok(vp_rel) = usize::try_from(meta.viewport_y) else {
                return;
            };
            if vp_rel >= row_count {
                return;
            }
            let screen_row = actual_vp_top.saturating_add(vp_rel);
            let Some(vis_targets) = needed_screen_rows.get(&screen_row) else {
                return;
            };
            let any_needed = vis_targets
                .iter()
                .any(|&vi| !captured_vis_rows.get(vi).copied().unwrap_or(true));
            if !any_needed {
                return;
            }

            let mut cells = Vec::with_capacity(col_count);
            let mut hasher = FxHasher::default();
            cell_iter.for_each_cell(|vt_cell| {
                if cells.len() >= col_count {
                    return;
                }
                let cell = convert_cell_ref(vt_cell, default_fg, default_bg, palette, render_theme);
                cell.hash(&mut hasher);
                cells.push(cell);
            });
            while cells.len() < col_count {
                let blank = RenderCell::blank(default_fg, default_bg);
                blank.hash(&mut hasher);
                cells.push(blank);
            }
            let row_hash = hasher.finish();
            let raw_id = meta.id.bits();

            for &vis_idx in vis_targets {
                if captured_vis_rows.get(vis_idx).copied().unwrap_or(true) {
                    continue;
                }
                let effective_row_id = if meta.id.is_none() {
                    [(screen_row as u64).saturating_add(1), row_hash | 1]
                } else {
                    raw_id
                };
                if let Some(dst_row) = rows_data.get_mut(vis_idx) {
                    let prev_id = prev_row_ids.get(vis_idx).copied();
                    let prev_hash = prev_row_hashes.get(vis_idx).copied();
                    let unchanged = !dims_changed
                        && prev_id == Some(effective_row_id)
                        && prev_hash == Some(row_hash);
                    dst_row.cells = cells.clone();
                    dst_row.row_id = effective_row_id;
                    dst_row.dirty = !unchanged;
                    if let Some(slot) = prev_row_ids.get_mut(vis_idx) {
                        *slot = effective_row_id;
                    }
                    if let Some(slot) = prev_row_hashes.get_mut(vis_idx) {
                        *slot = row_hash;
                    }
                    if let Some(flag) = captured_vis_rows.get_mut(vis_idx) {
                        *flag = true;
                    }
                }
            }
        })?;
        Ok(())
    }

    fn sync_folded_gutter_marks(
        &mut self,
        backend: &GhosttyBackend,
        projection: &crate::turns_ux::projection::VisualProjection,
        vis_vp_top: usize,
        rows: u16,
        theme: &RenderThemePalette,
    ) {
        self.snapshot.gutter_marks.clear();
        let turns = backend.semantic_turns();
        if turns.is_empty() || rows == 0 {
            return;
        }
        let vp_end = vis_vp_top
            .saturating_add(usize::from(rows))
            .saturating_sub(1);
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
            let (vis_first, vis_last) = projection.turn_visual_span(turn);
            if vis_last < vis_vp_top || vis_first > vp_end {
                continue;
            }
            let clamped_first = vis_first.max(vis_vp_top).saturating_sub(vis_vp_top);
            let clamped_last = vis_last.min(vp_end).saturating_sub(vis_vp_top);
            let start_row = u16::try_from(clamped_first).unwrap_or(u16::MAX);
            let end_row = u16::try_from(clamped_last).unwrap_or(u16::MAX);
            let color = match turn.exit_code {
                Some(0) => color_ok,
                Some(_) => color_err,
                None => color_run,
            };
            let selected = turn.folded
                || selected_range.is_some_and(|sel| {
                    turn.start_row <= sel.last_row && turn.end_row >= sel.first_row
                });
            self.snapshot.gutter_marks.push(TurnGutterMark {
                start_row,
                end_row,
                color,
                selected,
            });
        }
    }
}

fn blend_rgba(a: RenderRgba, b: RenderRgba, weight_b: f32) -> RenderRgba {
    let wb = weight_b.clamp(0.0, 1.0);
    let wa = 1.0 - wb;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix = |ca: u8, cb: u8| -> u8 {
        (f32::from(ca) * wa + f32::from(cb) * wb)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    RenderRgba::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

fn fold_bar_background(theme: &RenderThemePalette) -> RenderRgba {
    let accent = theme
        .ansi
        .get(4)
        .copied()
        .unwrap_or(RenderRgba::rgb(137, 180, 250));
    let lifted = blend_rgba(theme.bg, theme.fg, 0.10);
    blend_rgba(lifted, accent, 0.08)
}

/// Render one crisp folded-turn summary bar:
/// ` ▸ [command] · 200 lines hidden · exit 0`
/// with subtle fold-bar tint across the entire row width.
fn fill_folded_summary_row(
    cells: &mut Vec<RenderCell>,
    col_count: usize,
    command: Option<&str>,
    output_lines: usize,
    exit_code: Option<i64>,
    running: bool,
    theme: &RenderThemePalette,
) -> u64 {
    cells.clear();
    if cells.capacity() < col_count {
        cells.reserve(col_count.saturating_sub(cells.capacity()));
    }

    let bg = fold_bar_background(theme);
    let fg = theme.fg;
    let muted_fg = blend_rgba(theme.fg, theme.bg, 0.38);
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

    let status_color = match (exit_code, running) {
        (Some(0), _) => color_ok,
        (Some(_), _) => color_err,
        (None, true) => color_run,
        (None, false) => muted_fg,
    };

    let cmd_clean: String = command
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "command".to_owned());

    let lines_word = if output_lines == 1 { "line" } else { "lines" };
    let hidden_part = format!(" · {output_lines} {lines_word} hidden");
    let status_part = match (exit_code, running) {
        (Some(code), _) => format!(" · exit {code}"),
        (None, true) => " · running".to_owned(),
        (None, false) => String::new(),
    };

    // Reserve space for prefix ` ▸ ` (3 cols) + hidden_part + status_part + 1 trailing space.
    let suffix_len = hidden_part.chars().count() + status_part.chars().count();
    let max_cmd_chars = col_count.saturating_sub(suffix_len.saturating_add(4));
    let cmd_display = if cmd_clean.chars().count() > max_cmd_chars && max_cmd_chars > 1 {
        let truncated: String = cmd_clean
            .chars()
            .take(max_cmd_chars.saturating_sub(1))
            .collect();
        format!("{truncated}…")
    } else if max_cmd_chars == 0 {
        String::new()
    } else {
        cmd_clean
    };

    let mut hasher = FxHasher::default();
    let mut push_segment = |text: &str, seg_fg: RenderRgba, flags: CellFlags| {
        for ch in text.chars() {
            if cells.len() >= col_count {
                break;
            }
            let cell = RenderCell::from_char(ch, seg_fg, bg).with_flags(flags);
            cell.hash(&mut hasher);
            cells.push(cell);
        }
    };

    push_segment(" ", fg, CellFlags::empty());
    push_segment("▸", status_color, CellFlags::BOLD);
    push_segment(" ", fg, CellFlags::empty());
    push_segment(&cmd_display, fg, CellFlags::BOLD);
    push_segment(&hidden_part, muted_fg, CellFlags::empty());
    if !status_part.is_empty() {
        push_segment(&status_part, status_color, CellFlags::BOLD);
    }

    while cells.len() < col_count {
        let blank = RenderCell::blank(fg, bg);
        blank.hash(&mut hasher);
        cells.push(blank);
    }

    hasher.finish()
}
