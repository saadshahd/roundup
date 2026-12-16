use ghostty_vt::{PointCoord, PointTag, ScrollViewport};
use gpu_terminal_host::contract::{Screen, TurnRow};
use gpu_terminal_host::turns::SelectRange;

use super::GhosttyBackend;
use crate::events::TerminalEngineEvent;
use crate::turns_ux::SemanticTurn;
use crate::turns_ux::projection::VisualProjection;
use crate::turns_ux::view::{StickyTurnHeader, TurnMinimap};

impl GhosttyBackend {
    #[must_use]
    pub fn turns(&self) -> Vec<TurnRow> {
        self.turns.rows(&self.terminal)
    }

    #[must_use]
    pub fn semantic_turns(&self) -> Vec<SemanticTurn> {
        self.turns.semantic_turns(&self.terminal)
    }

    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
        let folded = self.turns.toggle_turn_fold(turn_index);
        self.clamp_folded_scroll();
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
        folded
    }

    pub fn set_turn_folded(&mut self, turn_index: usize, folded: bool) {
        self.turns.set_turn_folded(turn_index, folded);
        self.clamp_folded_scroll();
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
    }

    #[must_use]
    pub fn folded_turns(&self) -> Vec<usize> {
        self.turns.folded_turns()
    }

    #[must_use]
    pub fn sticky_turn_header(&self) -> Option<StickyTurnHeader> {
        self.turns
            .sticky_turn_header(&self.terminal, self.folded_scroll_offset)
    }

    #[must_use]
    pub fn copy_turn_output(&self, turn_index: usize) -> Option<String> {
        self.turns.copy_turn_output(&self.terminal, turn_index)
    }

    #[must_use]
    pub fn turn_minimap(&self) -> TurnMinimap {
        self.turns
            .turn_minimap(&self.terminal, self.folded_scroll_offset)
    }

    pub fn jump_to_turn(&mut self, turn_index: usize) -> bool {
        let Some(start_row) = self.turns.turn_start_row(turn_index) else {
            return false;
        };
        if self.turns.has_folded_turns() {
            let projection = self.turns.visual_projection(&self.terminal);
            let vp_rows = self.rows();
            let max_vis_top = projection.total_visual_rows().saturating_sub(vp_rows);
            let target_vis = projection.phys_to_vis(start_row).min(max_vis_top);
            self.folded_scroll_offset = if target_vis >= max_vis_top {
                None
            } else {
                Some(target_vis)
            };
        }
        let _ = self
            .terminal
            .scroll_viewport(ScrollViewport::Row(start_row));
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
        true
    }

    pub(crate) fn has_folded_turns(&self) -> bool {
        self.turns.has_folded_turns()
    }

    pub(crate) fn visual_projection(&self) -> VisualProjection {
        self.turns.visual_projection(&self.terminal)
    }

    pub(crate) fn folded_scroll_offset(&self) -> Option<usize> {
        self.folded_scroll_offset
    }

    pub(super) fn clamp_folded_scroll(&mut self) {
        if !self.turns.has_folded_turns() {
            self.folded_scroll_offset = None;
            return;
        }
        let projection = self.turns.visual_projection(&self.terminal);
        let max_vis_top = projection.total_visual_rows().saturating_sub(self.rows());
        if let Some(offset) = self.folded_scroll_offset {
            if offset >= max_vis_top {
                self.folded_scroll_offset = None;
            } else {
                self.folded_scroll_offset = Some(offset);
            }
        }
    }

    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        let range = self.turns.select_turn(index, extend, &self.terminal)?;
        let cols = self.terminal.cols().unwrap_or(80);
        let end_x = cols.saturating_sub(1);
        if let (Ok(start_y), Ok(end_y)) = (
            u32::try_from(range.first_row),
            u32::try_from(range.last_row),
        ) && let Ok(sel) = self.terminal.select_range(
            PointTag::Screen,
            PointCoord { x: 0, y: start_y },
            PointTag::Screen,
            PointCoord { x: end_x, y: end_y },
            false,
        ) {
            let _ = self.terminal.set_selection(Some(&sel));
        }
        self.selected_turn_range = Some(range);
        Some(range)
    }
}
