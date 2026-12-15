//! Turn view payloads: the sticky prompt header, the proportional minimap, and the
//! turn summaries they render from.

use ghostty_vt::Terminal;
use serde::{Deserialize, Serialize};

use super::SemanticTurnTracker;
use super::projection::{
    effective_physical_rows, resolve_visual_viewport_top, terminal_viewport_y, VisualRow,
};
use crate::backend::events::ProgramStatusEvent;

const COMMAND_PREVIEW_MAX_CHARS: usize = 64;

/// Sticky prompt header payload shown when the viewport is scrolled inside a long turn
/// whose prompt row scrolled above viewport row 0.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickyTurnHeader {
    pub turn_index: usize,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub exit_code: Option<i64>,
    pub running: bool,
    pub program_status: Option<ProgramStatusEvent>,
    pub output_lines: usize,
    pub folded: bool,
    pub start_row: usize,
    pub end_row: usize,
}

/// Proportional minimap segment for a single turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MinimapTurn {
    pub turn_index: usize,
    pub top_ratio: f64,
    pub height_ratio: f64,
    pub exit_code: Option<i64>,
    pub running: bool,
    pub folded: bool,
    pub command_preview: String,
    pub line_count: usize,
}

/// Proportional minimap geometry for the terminal scrollback and all tracked turns.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TurnMinimap {
    pub total_rows: usize,
    pub viewport_top_ratio: f64,
    pub viewport_height_ratio: f64,
    pub entries: Vec<MinimapTurn>,
}

impl SemanticTurnTracker {
    /// Return a `StickyTurnHeader` when the viewport is scrolled inside a long turn whose
    /// prompt row scrolled above viewport row 0.
    #[must_use]
    pub(crate) fn sticky_turn_header(
        &self,
        terminal: &Terminal,
        folded_scroll_offset: Option<usize>,
    ) -> Option<StickyTurnHeader> {
        let projection = self.visual_projection(terminal);
        let vp_rows = usize::from(terminal.rows().unwrap_or(24));

        let top_phys_row = if projection.has_folds() {
            let vis_vp_top = resolve_visual_viewport_top(
                &projection,
                terminal,
                vp_rows,
                folded_scroll_offset,
            );
            match projection.row_at(vis_vp_top)? {
                VisualRow::Screen { screen_row } => screen_row,
                // When row 0 is itself a folded turn bar, the prompt summary is already visible.
                VisualRow::FoldedTurn { .. } => return None,
            }
        } else {
            terminal_viewport_y(terminal)
        };

        for turn in self.semantic_turns(terminal) {
            if !turn.folded && turn.start_row < top_phys_row && turn.end_row >= top_phys_row {
                return Some(StickyTurnHeader {
                    turn_index: turn.turn_index,
                    command: turn.command,
                    cwd: turn.cwd,
                    exit_code: turn.exit_code,
                    running: turn.running,
                    program_status: turn.program_status,
                    output_lines: turn.output_lines,
                    folded: turn.folded,
                    start_row: turn.start_row,
                    end_row: turn.end_row,
                });
            }
        }
        None
    }

    /// Compute proportional minimap geometry for all tracked turns and the live viewport thumb.
    #[must_use]
    pub(crate) fn turn_minimap(
        &self,
        terminal: &Terminal,
        folded_scroll_offset: Option<usize>,
    ) -> TurnMinimap {
        let projection = self.visual_projection(terminal);
        let vp_rows = usize::from(terminal.rows().unwrap_or(24)).max(1);
        let turns = self.semantic_turns(terminal);

        let raw_total = if projection.has_folds() {
            projection.total_visual_rows()
        } else {
            effective_physical_rows(terminal)
        };
        let total_rows = raw_total.max(vp_rows).max(1);

        let vis_vp_top = if projection.has_folds() {
            resolve_visual_viewport_top(&projection, terminal, vp_rows, folded_scroll_offset)
        } else {
            terminal_viewport_y(terminal)
        };

        let denom = total_rows as f64;
        let viewport_top_ratio = (vis_vp_top as f64 / denom).clamp(0.0, 1.0);
        let viewport_height_ratio = (vp_rows.min(total_rows) as f64 / denom).clamp(0.0, 1.0);

        let entries = turns
            .iter()
            .map(|turn| {
                let (vis_first, vis_last) = projection.turn_visual_span(turn);
                let vis_span = vis_last.saturating_sub(vis_first).saturating_add(1);
                let physical_lines = turn.end_row.saturating_sub(turn.start_row).saturating_add(1);
                MinimapTurn {
                    turn_index: turn.turn_index,
                    top_ratio: (vis_first as f64 / denom).clamp(0.0, 1.0),
                    height_ratio: (vis_span as f64 / denom).clamp(0.0, 1.0),
                    exit_code: turn.exit_code,
                    running: turn.running,
                    folded: turn.folded,
                    command_preview: format_command_preview(turn.command.as_deref()),
                    line_count: physical_lines,
                }
            })
            .collect();

        TurnMinimap {
            total_rows,
            viewport_top_ratio,
            viewport_height_ratio,
            entries,
        }
    }
}

fn format_command_preview(command: Option<&str>) -> String {
    let Some(raw) = command else {
        return String::new();
    };
    let single_line: String = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single_line.chars();
    let preview: String = chars.by_ref().take(COMMAND_PREVIEW_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}
