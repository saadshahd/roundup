//! Logical turn text extraction: exact unwrapped output read between tracked anchors,
//! joining soft-wrapped rows and stripping trailing blank-cell padding.

use ghostty_vt::{PointCoord, PointTag, Terminal, Wide};

use super::SemanticTurnTracker;
use super::projection::{resolve_turn_bounds, screen_cursor_pos};

impl SemanticTurnTracker {
    /// Extract exact unwrapped logical text between the turn's `C` (output start) and `D`
    /// (command end, or live cursor if still running) tracked refs.
    #[must_use]
    pub(crate) fn copy_turn_output(
        &self,
        terminal: &Terminal,
        turn_index: usize,
    ) -> Option<String> {
        let turn = self.live_turns_iter().nth(turn_index)?;
        let cursor = screen_cursor_pos(terminal);
        let bounds = resolve_turn_bounds(turn, cursor)?;
        let (start_x, start_y) = bounds.output_start?;
        let (end_x, end_y) = bounds.end_point;

        if end_y < start_y || (end_y == start_y && end_x <= start_x) {
            return Some(String::new());
        }

        let (last_row, last_col_exclusive) = if end_x == 0 {
            let Some(prev_row) = end_y.checked_sub(1) else {
                return Some(String::new());
            };
            (prev_row, None)
        } else {
            (end_y, Some(end_x))
        };

        if last_row < start_y {
            return Some(String::new());
        }

        Some(extract_logical_range(
            terminal,
            start_y,
            start_x,
            last_row,
            last_col_exclusive,
        ))
    }
}

pub(super) fn extract_command_text(
    terminal: &Terminal,
    input_start: (usize, usize),
    output_start: (usize, usize),
) -> Option<String> {
    let (start_x, start_y) = input_start;
    let (end_x, end_y) = output_start;
    if end_y < start_y || (end_y == start_y && end_x <= start_x) {
        return None;
    }
    let (last_row, last_col_exclusive) = if end_x == 0 {
        let prev = end_y.checked_sub(1)?;
        (prev, None)
    } else {
        (end_y, Some(end_x))
    };
    if last_row < start_y {
        return None;
    }
    let raw = extract_logical_range(terminal, start_y, start_x, last_row, last_col_exclusive);
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Extract unwrapped logical UTF-8 text from `(start_x, start_y)` through `last_row`
/// (up to `last_col_exclusive` or end-of-line), joining soft-wrapped continuation rows
/// cleanly and stripping trailing blank-cell padding on hard line ends.
fn extract_logical_range(
    terminal: &Terminal,
    start_row: usize,
    start_col: usize,
    last_row: usize,
    last_col_exclusive: Option<usize>,
) -> String {
    let cols = usize::from(terminal.cols().unwrap_or(80));
    let total = terminal.total_rows().unwrap_or(0);
    if total == 0 || start_row >= total {
        return String::new();
    }
    let clamped_last = last_row.min(total.saturating_sub(1));
    let mut out = String::new();

    for row in start_row..=clamped_last {
        if row > start_row {
            let wrapped = u32::try_from(row)
                .ok()
                .and_then(|y| terminal.row_wrapped_continuation(PointTag::Screen, y).ok())
                .unwrap_or(false);
            if !wrapped {
                out.push('\n');
            }
        }

        let from_col = if row == start_row {
            start_col.min(cols)
        } else {
            0
        };
        let to_col = if row == clamped_last {
            last_col_exclusive.unwrap_or(cols).min(cols)
        } else {
            cols
        };
        if from_col >= to_col {
            continue;
        }

        let wraps_into_next = row < clamped_last
            && u32::try_from(row.saturating_add(1))
                .ok()
                .and_then(|y| terminal.row_wrapped_continuation(PointTag::Screen, y).ok())
                .unwrap_or(false);

        let row_text = read_screen_row_slice(terminal, row, from_col, to_col, !wraps_into_next);
        out.push_str(&row_text);
    }

    out
}

fn read_screen_row_slice(
    terminal: &Terminal,
    row: usize,
    from_col: usize,
    to_col: usize,
    trim_trailing_spaces: bool,
) -> String {
    let Ok(y) = u32::try_from(row) else {
        return String::new();
    };
    let mut text = String::with_capacity(to_col.saturating_sub(from_col));
    for col in from_col..to_col {
        let Ok(x) = u16::try_from(col) else {
            break;
        };
        let Ok(cell) = terminal.cell_at(PointTag::Screen, PointCoord { x, y }) else {
            text.push(' ');
            continue;
        };
        if matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
            continue;
        }
        if cell.has_text {
            if let Ok(cluster) = terminal.cell_graphemes_at(PointTag::Screen, PointCoord { x, y })
                && !cluster.is_empty()
            {
                text.push_str(&cluster);
                continue;
            }
            if let Some(ch) = char::from_u32(cell.codepoint) {
                text.push(ch);
            } else {
                text.push(' ');
            }
        } else {
            text.push(' ');
        }
    }
    if trim_trailing_spaces {
        let trimmed_len = text.trim_end_matches(' ').len();
        text.truncate(trimmed_len);
    }
    text
}
