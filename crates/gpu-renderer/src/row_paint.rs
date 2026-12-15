//! Rect-instance emission for one terminal row: coalesced backgrounds,
//! selection highlights, text decorations, turn gutter bars and the cursor,
//! plus the cell colour resolution every emitter and the shaper share.

use crate::box_drawing::{
    RECT_KIND_CURLY, RECT_KIND_DASHED, RECT_KIND_DOTTED, RECT_KIND_HOLLOW, RectInstance,
    solid_rect, styled_rect,
};
use crate::types::{
    CellFlags, CellMetrics, CursorState, CursorStyle, RenderCell, RenderRow, Rgba, ThemePalette,
    TurnGutterMark,
};

/// Coalesce the row's non-default cell backgrounds, then the selection
/// highlight overlay on top, into solid `RectInstance`s.
pub(crate) fn emit_row_backgrounds(
    y_px: f32,
    row: &RenderRow,
    limit: usize,
    theme: &ThemePalette,
    metrics: CellMetrics,
    out: &mut Vec<RectInstance>,
) {
    let cell_w = metrics.cell_width_px;
    let cell_h = metrics.cell_height_px;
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

/// Emit the cell's decorations: underlines (curly, double, dotted, dashed,
/// plain) and strikethrough, as styled or solid rect instances.
pub(crate) fn emit_cell_decorations(
    x_px: f32,
    y_px: f32,
    w_px: f32,
    cell: &RenderCell,
    fg: Rgba,
    metrics: CellMetrics,
    out: &mut Vec<RectInstance>,
) {
    let dec_color = cell.underline_color.unwrap_or(fg);
    let thick = metrics.underline_thickness_px;
    let ul_y = y_px + metrics.underline_offset_px;

    if cell.flags.contains(CellFlags::CURLY_UNDERLINE) {
        let band_h = (thick * 3.0).max(3.0 * metrics.dpr);
        let top = (ul_y - thick).min(y_px + metrics.cell_height_px - band_h);
        out.push(styled_rect(
            [x_px, top, w_px, band_h],
            dec_color,
            [
                RECT_KIND_CURLY,
                thick,
                (metrics.cell_width_px * 0.75).max(4.0),
                x_px,
            ],
        ));
    } else if cell.flags.contains(CellFlags::DOUBLE_UNDERLINE) {
        out.push(solid_rect(x_px, ul_y - thick, w_px, thick, dec_color));
        out.push(solid_rect(
            x_px,
            (ul_y + thick).min(y_px + metrics.cell_height_px - thick),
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
                (metrics.cell_width_px * 0.65).max(4.0),
                x_px,
            ],
        ));
    } else if cell.flags.contains(CellFlags::UNDERLINE) {
        out.push(solid_rect(x_px, ul_y, w_px, thick, dec_color));
    }

    if cell.flags.contains(CellFlags::STRIKETHROUGH) {
        let strike_y = y_px + metrics.strikethrough_offset_px;
        out.push(solid_rect(x_px, strike_y, w_px, thick, fg));
    }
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

/// The cell's effective foreground and background, with inverse video,
/// the selection foreground and dimming applied.
pub(crate) fn resolve_cell_colors(cell: &RenderCell, theme: &ThemePalette) -> (Rgba, Rgba) {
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
