use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use ghostty_vt::{PointCoord, PointTag};
use gpu_terminal_host::contract::{PrintedLink, Screen};
use gpu_terminal_host::links::{
    self, BoxRow, CellRef, GridCell, GridRow, LogicalLine, SuffixSource,
};

use crate::events::{HoverSegment, LinkHover};
use crate::screen_view::ScreenView;

const MAX_LINK_SCAN_ROWS: usize = 64;
const MAX_BOXED_SCAN_ROWS: usize = 3;
const ROW_CACHE_LIMIT: usize = 1024;

pub(crate) struct ScannedRow {
    row: GridRow,
    boxed: Option<BoxRow>,
}

pub(crate) type RowCache = RefCell<HashMap<usize, Arc<ScannedRow>>>;

pub(crate) struct LinkHit {
    pub(crate) printed: PrintedLink,
    pub(crate) hover: LinkHover,
}

enum Osc8Hit {
    Allowed {
        url: String,
        from: (usize, usize),
        to: (usize, usize),
    },
    Disallowed,
    None,
}

fn screen_hyperlink(view: &ScreenView, abs_row: usize, col: usize) -> Option<String> {
    let (Ok(x), Ok(y)) = (u16::try_from(col), u32::try_from(abs_row)) else {
        return None;
    };
    let coord = PointCoord { x, y };
    if let Ok(Some(uri)) = view.terminal().hyperlink_at(PointTag::Screen, coord)
        && !uri.is_empty()
    {
        return Some(uri);
    }
    if col > 0
        && let Ok(cell) = view.terminal().cell_at(PointTag::Screen, coord)
        && cell.wide == ghostty_vt::Wide::SpacerTail
        && let Ok(prev_x) = u16::try_from(col - 1)
        && let Ok(Some(uri)) = view
            .terminal()
            .hyperlink_at(PointTag::Screen, PointCoord { x: prev_x, y })
        && !uri.is_empty()
    {
        return Some(uri);
    }
    None
}

fn cell_width_at(view: &ScreenView, abs_row: usize, col: usize) -> usize {
    let (Ok(x), Ok(y)) = (u16::try_from(col), u32::try_from(abs_row)) else {
        return 1;
    };
    match view
        .terminal()
        .cell_at(PointTag::Screen, PointCoord { x, y })
    {
        Ok(cell) if cell.wide == ghostty_vt::Wide::Wide => 2,
        _ => 1,
    }
}

fn is_blank_screen_cell(view: &ScreenView, abs_row: usize, col: usize) -> bool {
    let (Ok(x), Ok(y)) = (u16::try_from(col), u32::try_from(abs_row)) else {
        return true;
    };
    let coord = PointCoord { x, y };
    let Ok(cell) = view.terminal().cell_at(PointTag::Screen, coord) else {
        return true;
    };
    if matches!(
        cell.wide,
        ghostty_vt::Wide::SpacerTail | ghostty_vt::Wide::SpacerHead
    ) {
        return false;
    }
    if !cell.has_text {
        return true;
    }
    view.terminal()
        .cell_graphemes_at(PointTag::Screen, coord)
        .is_ok_and(|text| text.is_empty() || text == " ")
}

fn trimmed_row_end(view: &ScreenView, abs_row: usize, cols: usize) -> usize {
    let mut end = cols;
    while end > 0 && is_blank_screen_cell(view, abs_row, end - 1) {
        end -= 1;
    }
    end
}

fn wrapped_segments(
    view: &ScreenView,
    from: (usize, usize),
    to: (usize, usize),
    to_width: usize,
    cols: usize,
) -> Vec<HoverSegment> {
    let viewport_y = view.viewport_y();
    let visible_end = viewport_y.saturating_add(view.rows());
    let mut segments = Vec::new();
    for abs_row in from.0..=to.0 {
        if abs_row < viewport_y || abs_row >= visible_end {
            continue;
        }
        let start_col = if abs_row == from.0 { from.1 } else { 0 };
        let end_col = if abs_row == to.0 {
            to.1.saturating_add(to_width.max(1)).min(cols)
        } else {
            trimmed_row_end(view, abs_row, cols)
        };
        if start_col < end_col {
            segments.push(HoverSegment {
                row: abs_row - viewport_y,
                start_col,
                end_col,
            });
        }
    }
    segments
}

fn osc8_at(view: &ScreenView, abs_row: usize, col: usize, cols: usize, total: usize) -> Osc8Hit {
    let Some(uri) = screen_hyperlink(view, abs_row, col) else {
        return Osc8Hit::None;
    };
    let Some(allowed) = links::allowed_hyperlink_url(&uri) else {
        return Osc8Hit::Disallowed;
    };

    let min_row = abs_row.saturating_sub(MAX_LINK_SCAN_ROWS);
    let max_row = abs_row
        .saturating_add(MAX_LINK_SCAN_ROWS)
        .min(total.saturating_sub(1));

    let mut from = (abs_row, col);
    loop {
        if from.1 > 0 && screen_hyperlink(view, from.0, from.1 - 1).as_deref() == Some(&uri) {
            from.1 -= 1;
            continue;
        }
        if from.1 == 0
            && from.0 > min_row
            && view.is_wrapped(from.0)
            && screen_hyperlink(view, from.0 - 1, cols.saturating_sub(1)).as_deref() == Some(&uri)
        {
            from.0 -= 1;
            from.1 = cols.saturating_sub(1);
            continue;
        }
        break;
    }

    let mut to = (abs_row, col);
    loop {
        if to.1 + 1 < cols && screen_hyperlink(view, to.0, to.1 + 1).as_deref() == Some(&uri) {
            to.1 += 1;
            continue;
        }
        if to.1 + 1 == cols
            && to.0 < max_row
            && view.is_wrapped(to.0 + 1)
            && screen_hyperlink(view, to.0 + 1, 0).as_deref() == Some(&uri)
        {
            to.0 += 1;
            to.1 = 0;
            continue;
        }
        break;
    }

    while from < to && is_blank_screen_cell(view, from.0, from.1) {
        if from.1 + 1 < cols {
            from.1 += 1;
        } else {
            from.0 += 1;
            from.1 = 0;
        }
    }
    while to > from && is_blank_screen_cell(view, to.0, to.1) {
        if to.1 > 0 {
            to.1 -= 1;
        } else {
            to.0 -= 1;
            to.1 = cols.saturating_sub(1);
        }
    }

    let pos = (abs_row, col);
    if pos >= from && pos <= to && !is_blank_screen_cell(view, from.0, from.1) {
        Osc8Hit::Allowed {
            url: allowed,
            from,
            to,
        }
    } else {
        Osc8Hit::None
    }
}

fn scanned_row_at(view: &ScreenView, cache: &RowCache, abs_row: usize) -> Arc<ScannedRow> {
    if let Some(scanned) = cache.borrow().get(&abs_row) {
        return Arc::clone(scanned);
    }
    let row = read_grid_row(view, abs_row, false);
    let scanned = Arc::new(ScannedRow {
        boxed: links::box_row(&row),
        row,
    });
    let mut rows = cache.borrow_mut();
    if rows.len() >= ROW_CACHE_LIMIT {
        rows.clear();
    }
    rows.insert(abs_row, Arc::clone(&scanned));
    scanned
}

fn grid_row_at(view: &ScreenView, cache: &RowCache, abs_row: usize, wrapped: bool) -> GridRow {
    GridRow {
        wrapped,
        ..scanned_row_at(view, cache, abs_row).row.clone()
    }
}

fn read_grid_row(view: &ScreenView, abs_row: usize, wrapped: bool) -> GridRow {
    let cols = view.cols();
    let terminal = view.terminal();
    let mut cells = Vec::with_capacity(cols);
    let y = u32::try_from(abs_row).ok();
    for col in 0..cols {
        let coord = match (u16::try_from(col), y) {
            (Ok(x), Some(y)) => PointCoord { x, y },
            _ => break,
        };
        let Ok(cell) = terminal.cell_at(PointTag::Screen, coord) else {
            cells.push(GridCell {
                text: " ".to_owned(),
                width: 1,
            });
            continue;
        };
        match cell.wide {
            ghostty_vt::Wide::SpacerTail | ghostty_vt::Wide::SpacerHead => {
                cells.push(GridCell {
                    text: String::new(),
                    width: 0,
                });
            }
            wide => {
                let width = if wide == ghostty_vt::Wide::Wide { 2 } else { 1 };
                let text = if cell.has_text {
                    terminal
                        .cell_graphemes_at(PointTag::Screen, coord)
                        .ok()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| " ".to_owned())
                } else {
                    " ".to_owned()
                };
                cells.push(GridCell { text, width });
            }
        }
    }
    GridRow {
        row: abs_row,
        wrapped,
        cells,
    }
}

fn boxed_hit(
    view: &ScreenView,
    line: &LogicalLine,
    col: usize,
    abs_row: usize,
    suffixes: &dyn SuffixSource,
) -> Option<LinkHit> {
    let viewport_y = view.viewport_y();
    let visible_end = viewport_y.saturating_add(view.rows());
    for found in links::find_targets(&line.text, true, suffixes) {
        let Some(slice) = line.cells.get(found.start..found.end) else {
            continue;
        };
        let mut clicked_head: Option<CellRef> = None;
        let mut clicked_tail: Option<CellRef> = None;
        for &cell in slice {
            if cell.row != abs_row {
                continue;
            }
            if clicked_head.is_none() {
                clicked_head = Some(cell);
            }
            clicked_tail = Some(cell);
        }
        let (Some(head), Some(tail)) = (clicked_head, clicked_tail) else {
            continue;
        };
        let first_col = head.col;
        let last_col = tail.col + usize::from(tail.width).saturating_sub(1);
        if !(first_col..=last_col).contains(&col) {
            continue;
        }

        let mut segments: Vec<HoverSegment> = Vec::new();
        for &cell in slice {
            if cell.row < viewport_y || cell.row >= visible_end {
                continue;
            }
            let view_row = cell.row - viewport_y;
            let cell_end = cell.col.saturating_add(usize::from(cell.width).max(1));
            if let Some(last) = segments.last_mut().filter(|seg| seg.row == view_row) {
                last.start_col = last.start_col.min(cell.col);
                last.end_col = last.end_col.max(cell_end);
            } else {
                segments.push(HoverSegment {
                    row: view_row,
                    start_col: cell.col,
                    end_col: cell_end,
                });
            }
        }
        return Some(LinkHit {
            printed: found.printed,
            hover: LinkHover { segments },
        });
    }
    None
}

fn logical_hit(
    view: &ScreenView,
    line: &LogicalLine,
    cols: usize,
    col: usize,
    abs_row: usize,
    suffixes: &dyn SuffixSource,
) -> Option<LinkHit> {
    for found in links::find_targets(&line.text, true, suffixes) {
        let (Some(&from), Some(&to)) = (
            line.cells.get(found.start),
            line.cells.get(found.end.checked_sub(1)?),
        ) else {
            continue;
        };
        if abs_row < from.row || abs_row > to.row {
            continue;
        }
        let first_col = if abs_row == from.row { from.col } else { 0 };
        let last_col = if abs_row == to.row {
            to.col + usize::from(to.width).saturating_sub(1)
        } else {
            cols.saturating_sub(1)
        };
        if !(first_col..=last_col).contains(&col) {
            continue;
        }
        let segments = wrapped_segments(
            view,
            (from.row, from.col),
            (to.row, to.col),
            usize::from(to.width).max(1),
            cols,
        );
        return Some(LinkHit {
            printed: found.printed,
            hover: LinkHover { segments },
        });
    }
    None
}

pub(crate) fn link_hit_at(
    view: &ScreenView,
    col: usize,
    row: usize,
    suffixes: &dyn SuffixSource,
    cache: &RowCache,
) -> Option<LinkHit> {
    let cols = view.cols();
    let rows = view.rows();
    if col >= cols || row >= rows {
        return None;
    }
    let total = view.terminal().total_rows().unwrap_or(0);
    let abs_row = view.viewport_y().saturating_add(row);
    if abs_row >= total {
        return None;
    }

    match osc8_at(view, abs_row, col, cols, total) {
        Osc8Hit::Allowed { url, from, to } => {
            let to_width = cell_width_at(view, to.0, to.1);
            let segments = wrapped_segments(view, from, to, to_width, cols);
            return Some(LinkHit {
                printed: PrintedLink::Url { url },
                hover: LinkHover { segments },
            });
        }
        Osc8Hit::Disallowed => return None,
        Osc8Hit::None => {}
    }

    let current = scanned_row_at(view, cache, abs_row);
    if current.boxed.is_some() {
        let min_row = abs_row.saturating_sub(MAX_BOXED_SCAN_ROWS);
        let max_row = abs_row
            .saturating_add(MAX_BOXED_SCAN_ROWS)
            .min(total.saturating_sub(1));
        let mut scanned = Vec::new();
        let mut r = abs_row;
        while r > min_row {
            r -= 1;
            let candidate = scanned_row_at(view, cache, r);
            if candidate.boxed.is_none() {
                break;
            }
            scanned.push(candidate);
        }
        scanned.reverse();
        let local_row = scanned.len();
        scanned.push(current);
        let mut r = abs_row;
        while r < max_row {
            r += 1;
            let candidate = scanned_row_at(view, cache, r);
            if candidate.boxed.is_none() {
                break;
            }
            scanned.push(candidate);
        }
        let rows: Vec<&BoxRow> = scanned
            .iter()
            .filter_map(|row| row.boxed.as_ref())
            .collect();
        let boxed = links::boxed_line(&rows, local_row)?;
        return boxed_hit(view, &boxed, col, abs_row, suffixes);
    }

    let min_row = abs_row.saturating_sub(MAX_LINK_SCAN_ROWS);
    let max_row = abs_row
        .saturating_add(MAX_LINK_SCAN_ROWS)
        .min(total.saturating_sub(1));
    let mut start = abs_row;
    while start > min_row && view.is_wrapped(start) {
        start -= 1;
    }
    let mut end = abs_row;
    while end < max_row && view.is_wrapped(end + 1) {
        end += 1;
    }
    let mut grid_rows = Vec::with_capacity(end.saturating_sub(start) + 1);
    for r in start..=end {
        let wrapped = r > start && view.is_wrapped(r);
        grid_rows.push(grid_row_at(view, cache, r, wrapped));
    }
    let local_row = abs_row.saturating_sub(start);
    let logical = links::logical_line(&grid_rows, local_row)?;
    logical_hit(view, &logical, cols, col, abs_row, suffixes)
}
