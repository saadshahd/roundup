use ghostty_vt::{PointCoord, PointTag};
use gpu_terminal_host::contract::Screen;

use super::GhosttyBackend;
use crate::events::TerminalEngineEvent;

impl GhosttyBackend {
    pub fn begin_selection(
        &mut self,
        x_px: f32,
        y_px: f32,
        click_count: isize,
    ) -> Vec<TerminalEngineEvent> {
        if self.is_mouse_tracking() {
            return self.drain_events();
        }
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return self.drain_events();
        };
        self.select_dragged = false;
        let selection = match click_count {
            2 => self
                .terminal
                .select_word_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
            3 => self
                .terminal
                .select_line_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
            _ => {
                self.select_anchor = Some(coord);
                let _ = self.terminal.set_selection(None);
                None
            }
        };
        if let Some(selection) = selection {
            let _ = self.terminal.set_selection(Some(&selection));
        }
        self.drain_events()
    }

    pub fn extend_selection(&mut self, x_px: f32, y_px: f32) -> Vec<TerminalEngineEvent> {
        let Some(anchor) = self.select_anchor else {
            return self.drain_events();
        };
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return self.drain_events();
        };
        if !self.select_dragged && coord == anchor {
            return self.drain_events();
        }
        self.select_dragged = true;
        if let Ok(selection) =
            self.terminal
                .select_range(PointTag::Screen, anchor, PointTag::Screen, coord, false)
        {
            let _ = self.terminal.set_selection(Some(&selection));
        }
        self.drain_events()
    }

    pub fn end_selection(&mut self) -> Vec<TerminalEngineEvent> {
        self.select_anchor = None;
        self.select_dragged = false;
        self.drain_events()
    }

    fn viewport_coord(&self, x_px: f32, y_px: f32) -> Option<PointCoord> {
        let cols = self.cols();
        let rows = self.rows();
        if x_px < 0.0 || y_px < 0.0 || cols == 0 || rows == 0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let col = ((x_px / self.cell_width_px.max(1) as f32).floor() as usize).min(cols - 1);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let row = ((y_px / self.cell_height_px.max(1) as f32).floor() as usize).min(rows - 1);
        Some(PointCoord {
            x: u16::try_from(col).unwrap_or(u16::MAX),
            y: u32::try_from(self.viewport_y().saturating_add(row)).unwrap_or(u32::MAX),
        })
    }
}
