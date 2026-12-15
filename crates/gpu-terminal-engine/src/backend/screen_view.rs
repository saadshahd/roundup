//! Read-only `Screen` views over the VT grid: `TerminalScreenView` lets turn tracking and
//! host helpers inspect screen rows without borrowing all of `GhosttyBackend`.

use ghostty_vt::{CursorPos, PointCoord, PointTag, Terminal, Wide};
use gpu_terminal_host::contract::Screen;

use super::GhosttyBackend;

/// Lightweight read-only `Screen` view over `&Terminal` so `Turns` can inspect screen rows
/// without borrowing all of `GhosttyBackend`.
pub(super) struct TerminalScreenView<'a> {
    pub(super) terminal: &'a Terminal,
}

impl Screen for TerminalScreenView<'_> {
    fn line_trimmed(&self, row: usize) -> Option<String> {
        self.line_full(row).map(|s| s.trim_end().to_owned())
    }

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
        let total = self.terminal.total_rows().unwrap_or(0);
        if row >= total {
            return None;
        }
        let cols = self.cols();
        let y = u32::try_from(row).ok()?;
        let start = from_col.min(cols);
        let end = to_col.unwrap_or(cols).min(cols);
        if start >= end {
            return Some(String::new());
        }
        let mut out = String::with_capacity(end.saturating_sub(start));
        for col in start..end {
            let Ok(x) = u16::try_from(col) else {
                break;
            };
            let Ok(cell) = self
                .terminal
                .cell_at(PointTag::Screen, PointCoord { x, y })
            else {
                out.push(' ');
                continue;
            };
            if matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
                continue;
            }
            if cell.has_text {
                if let Ok(cluster) = self
                    .terminal
                    .cell_graphemes_at(PointTag::Screen, PointCoord { x, y })
                    && !cluster.is_empty()
                {
                    out.push_str(&cluster);
                    continue;
                }
                if let Some(ch) = char::from_u32(cell.codepoint) {
                    out.push(ch);
                } else {
                    out.push(' ');
                }
            } else {
                out.push(' ');
            }
        }
        Some(out.trim_end().to_owned())
    }

    fn line_full(&self, row: usize) -> Option<String> {
        let total = self.terminal.total_rows().unwrap_or(0);
        if row >= total {
            return None;
        }
        let cols = self.cols();
        let y = u32::try_from(row).ok()?;
        let mut out = String::with_capacity(cols);
        for col in 0..cols {
            let Ok(x) = u16::try_from(col) else {
                break;
            };
            let Ok(cell) = self
                .terminal
                .cell_at(PointTag::Screen, PointCoord { x, y })
            else {
                out.push(' ');
                continue;
            };
            if matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
                continue;
            }
            if cell.has_text {
                if let Ok(cluster) = self
                    .terminal
                    .cell_graphemes_at(PointTag::Screen, PointCoord { x, y })
                    && !cluster.is_empty()
                {
                    out.push_str(&cluster);
                    continue;
                }
                if let Some(ch) = char::from_u32(cell.codepoint) {
                    out.push(ch);
                } else {
                    out.push(' ');
                }
            } else {
                out.push(' ');
            }
        }
        Some(out)
    }

    fn is_wrapped(&self, row: usize) -> bool {
        let Ok(y) = u32::try_from(row) else {
            return false;
        };
        self.terminal
            .row_wrapped_continuation(PointTag::Screen, y)
            .unwrap_or(false)
    }

    fn cursor(&self) -> (usize, usize) {
        let base = self.base_y();
        let cur = self.terminal.cursor().unwrap_or(CursorPos {
            x: 0,
            y: 0,
            pending_wrap: false,
            visible: true,
            at_prompt: false,
        });
        (
            base.saturating_add(usize::from(cur.y)),
            usize::from(cur.x),
        )
    }

    fn cols(&self) -> usize {
        usize::from(self.terminal.cols().unwrap_or(80))
    }

    fn rows(&self) -> usize {
        usize::from(self.terminal.rows().unwrap_or(24))
    }

    fn base_y(&self) -> usize {
        self.terminal.scrollback_rows().unwrap_or(0)
    }

    fn viewport_y(&self) -> usize {
        self.terminal
            .scrollbar()
            .ok()
            .and_then(|sb| usize::try_from(sb.offset).ok())
            .unwrap_or(0)
    }
}

impl Screen for GhosttyBackend {
    fn line_trimmed(&self, row: usize) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_trimmed(row)
    }

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_slice(row, from_col, to_col)
    }

    fn line_full(&self, row: usize) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_full(row)
    }

    fn is_wrapped(&self, row: usize) -> bool {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .is_wrapped(row)
    }

    fn cursor(&self) -> (usize, usize) {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .cursor()
    }

    fn cols(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .cols()
    }

    fn rows(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .rows()
    }

    fn base_y(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .base_y()
    }

    fn viewport_y(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .viewport_y()
    }
}
