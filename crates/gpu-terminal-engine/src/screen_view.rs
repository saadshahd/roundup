use ghostty_vt::{PointCoord, PointTag, Terminal};
use gpu_terminal_host::contract::Screen;

pub struct ScreenView {
    terminal: Terminal,
}

impl ScreenView {
    #[must_use]
    pub fn new(terminal: Terminal) -> Self {
        Self { terminal }
    }

    #[must_use]
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    fn total(&self) -> usize {
        self.terminal.total_rows().unwrap_or(0)
    }

    fn cell_text(&self, row: usize, col: usize) -> Option<String> {
        let coord = PointCoord {
            x: u16::try_from(col).ok()?,
            y: u32::try_from(row).ok()?,
        };
        let cell = self.terminal.cell_at(PointTag::Screen, coord).ok()?;
        if !cell.has_text {
            return Some(" ".to_owned());
        }
        match cell.wide {
            ghostty_vt::Wide::SpacerTail | ghostty_vt::Wide::SpacerHead => Some(String::new()),
            _ => self
                .terminal
                .cell_graphemes_at(PointTag::Screen, coord)
                .ok(),
        }
    }

    fn collect(&self, row: usize, from: usize, to: Option<usize>) -> Option<String> {
        if row >= self.total() {
            return None;
        }
        let end = to.unwrap_or_else(|| self.cols()).min(self.cols());
        let mut text = String::new();
        for col in from..end {
            text.push_str(&self.cell_text(row, col)?);
        }
        Some(text)
    }
}

impl Screen for ScreenView {
    fn line_trimmed(&self, row: usize) -> Option<String> {
        self.collect(row, 0, None)
            .map(|text| text.trim_end().to_owned())
    }

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
        self.collect(row, from_col, to_col)
            .map(|text| text.trim_end().to_owned())
    }

    fn line_full(&self, row: usize) -> Option<String> {
        self.collect(row, 0, None)
    }

    fn is_wrapped(&self, row: usize) -> bool {
        match u32::try_from(row) {
            Ok(y) if row < self.total() => self
                .terminal
                .row_wrapped_continuation(PointTag::Screen, y)
                .unwrap_or(false),
            _ => false,
        }
    }

    fn cursor(&self) -> (usize, usize) {
        match self.terminal.cursor() {
            Ok(cursor) => (
                self.base_y().saturating_add(usize::from(cursor.y)),
                usize::from(cursor.x),
            ),
            Err(_) => (self.base_y(), 0),
        }
    }

    fn cols(&self) -> usize {
        self.terminal.cols().map_or(0, usize::from)
    }

    fn rows(&self) -> usize {
        self.terminal.rows().map_or(0, usize::from)
    }

    fn base_y(&self) -> usize {
        self.terminal.scrollback_rows().unwrap_or(0)
    }

    fn viewport_y(&self) -> usize {
        self.terminal
            .scrollbar()
            .ok()
            .and_then(|bar| usize::try_from(bar.offset).ok())
            .unwrap_or(0)
    }
}
