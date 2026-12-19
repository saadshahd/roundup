use ghostty_vt::{PointCoord, PointTag};
use gpu_terminal_host::contract::{PrintedLink, Screen};
use gpu_terminal_host::links::{self, GridCell, GridRow, SuffixSource};

use crate::screen_view::ScreenView;

const MAX_LINK_SCAN_ROWS: usize = 64;

enum Osc8Hit {
    Allowed(String),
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
        Osc8Hit::Allowed(allowed)
    } else {
        Osc8Hit::None
    }
}

fn grid_row_at(view: &ScreenView, abs_row: usize, wrapped: bool) -> GridRow {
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

pub(crate) fn link_at(
    view: &ScreenView,
    col: usize,
    row: usize,
    suffixes: &dyn SuffixSource,
) -> Option<PrintedLink> {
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
        Osc8Hit::Allowed(url) => return Some(PrintedLink::Url { url }),
        Osc8Hit::Disallowed => return None,
        Osc8Hit::None => {}
    }

    let current_row = grid_row_at(view, abs_row, view.is_wrapped(abs_row));
    if links::is_boxed_row(&current_row) {
        let min_row = abs_row.saturating_sub(MAX_LINK_SCAN_ROWS);
        let max_row = abs_row
            .saturating_add(MAX_LINK_SCAN_ROWS)
            .min(total.saturating_sub(1));
        let mut boxed_rows = Vec::new();
        let mut r = abs_row;
        while r > min_row {
            r -= 1;
            let candidate = grid_row_at(view, r, view.is_wrapped(r));
            if !links::is_boxed_row(&candidate) {
                break;
            }
            boxed_rows.push(candidate);
        }
        boxed_rows.reverse();
        let local_row = boxed_rows.len();
        boxed_rows.push(current_row);
        let mut r = abs_row;
        while r < max_row {
            r += 1;
            let candidate = grid_row_at(view, r, view.is_wrapped(r));
            if !links::is_boxed_row(&candidate) {
                break;
            }
            boxed_rows.push(candidate);
        }
        let boxed = links::boxed_line(&boxed_rows, local_row)?;
        return links::boxed_link_at(&boxed, col, abs_row, true, suffixes);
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
        if r == abs_row {
            grid_rows.push(GridRow {
                wrapped,
                ..current_row.clone()
            });
        } else {
            grid_rows.push(grid_row_at(view, r, wrapped));
        }
    }
    let local_row = abs_row.saturating_sub(start);
    let logical = links::logical_line(&grid_rows, local_row)?;
    links::link_at(&logical, cols, col, abs_row, true, suffixes)
}
