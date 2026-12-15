//! Fold-aware viewport projection: the compact row mapping that collapses folded turns
//! into single summary rows, plus the live screen-coordinate resolution of tracked anchors.

use ghostty_vt::{PointTag, Terminal};

use super::{SemanticTurn, SemanticTurnTracker, TrackedTurn};

/// One row in the folded-aware visual viewport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VisualRow {
    /// Physical terminal buffer row at absolute `PointTag::Screen` row index.
    Screen { screen_row: usize },
    /// Single collapsed summary bar for a folded turn.
    FoldedTurn {
        turn_id: u64,
        turn_index: usize,
        start_row: usize,
        end_row: usize,
        output_lines: usize,
        command: Option<String>,
        exit_code: Option<i64>,
        running: bool,
    },
}

#[derive(Clone, Debug)]
enum VisualSegment {
    Unfolded {
        vis_start: usize,
        phys_start: usize,
        len: usize,
    },
    Folded {
        vis_row: usize,
        turn_id: u64,
        turn_index: usize,
        phys_start: usize,
        phys_end: usize,
        output_lines: usize,
        command: Option<String>,
        exit_code: Option<i64>,
        running: bool,
    },
}

impl VisualSegment {
    fn vis_start(&self) -> usize {
        match self {
            Self::Unfolded { vis_start, .. } => *vis_start,
            Self::Folded { vis_row, .. } => *vis_row,
        }
    }

    fn vis_len(&self) -> usize {
        match self {
            Self::Unfolded { len, .. } => *len,
            Self::Folded { .. } => 1,
        }
    }

    fn vis_end_exclusive(&self) -> usize {
        self.vis_start().saturating_add(self.vis_len())
    }

    fn phys_end_inclusive(&self) -> usize {
        match self {
            Self::Unfolded {
                phys_start, len, ..
            } => phys_start.saturating_add(len.saturating_sub(1)),
            Self::Folded { phys_end, .. } => *phys_end,
        }
    }
}

/// Compact O(#turns) mapping between physical `Screen` rows and folded visual rows.
#[derive(Clone, Debug)]
pub(crate) struct VisualProjection {
    segments: Vec<VisualSegment>,
    total_visual_rows: usize,
    total_physical_rows: usize,
    has_folds: bool,
}

impl VisualProjection {
    pub(crate) fn total_visual_rows(&self) -> usize {
        self.total_visual_rows
    }

    pub(crate) fn has_folds(&self) -> bool {
        self.has_folds
    }

    /// Resolve a visual row index into either a physical `Screen` row or a folded summary bar.
    pub(crate) fn row_at(&self, vis_row: usize) -> Option<VisualRow> {
        if vis_row >= self.total_visual_rows {
            return None;
        }
        let idx = self
            .segments
            .partition_point(|seg| seg.vis_end_exclusive() <= vis_row);
        let seg = self.segments.get(idx)?;
        match seg {
            VisualSegment::Unfolded {
                vis_start,
                phys_start,
                len,
            } => {
                let offset = vis_row.checked_sub(*vis_start)?;
                if offset >= *len {
                    return None;
                }
                Some(VisualRow::Screen {
                    screen_row: phys_start.saturating_add(offset),
                })
            }
            VisualSegment::Folded {
                vis_row: seg_vis,
                turn_id,
                turn_index,
                phys_start,
                phys_end,
                output_lines,
                command,
                exit_code,
                running,
            } => {
                if *seg_vis != vis_row {
                    return None;
                }
                Some(VisualRow::FoldedTurn {
                    turn_id: *turn_id,
                    turn_index: *turn_index,
                    start_row: *phys_start,
                    end_row: *phys_end,
                    output_lines: *output_lines,
                    command: command.clone(),
                    exit_code: *exit_code,
                    running: *running,
                })
            }
        }
    }

    /// Map a physical `Screen` row to its visual row (folded turns collapse to their summary row).
    pub(crate) fn phys_to_vis(&self, phys_row: usize) -> usize {
        if self.segments.is_empty() {
            return phys_row.min(self.total_visual_rows);
        }
        let idx = self
            .segments
            .partition_point(|seg| seg.phys_end_inclusive() < phys_row);
        let Some(seg) = self.segments.get(idx) else {
            return self.total_visual_rows.saturating_sub(1);
        };
        match seg {
            VisualSegment::Unfolded {
                vis_start,
                phys_start,
                len,
            } => {
                let offset = phys_row
                    .saturating_sub(*phys_start)
                    .min(len.saturating_sub(1));
                vis_start.saturating_add(offset)
            }
            VisualSegment::Folded { vis_row, .. } => *vis_row,
        }
    }

    /// Map a visual row to a representative physical `Screen` row.
    pub(crate) fn vis_to_phys(&self, vis_row: usize) -> usize {
        match self.row_at(vis_row) {
            Some(VisualRow::Screen { screen_row }) => screen_row,
            Some(VisualRow::FoldedTurn { start_row, .. }) => start_row,
            None => self.total_physical_rows.saturating_sub(1),
        }
    }

    /// Visual row span `(first_vis, last_vis)` inclusive for a resolved turn.
    pub(crate) fn turn_visual_span(&self, turn: &SemanticTurn) -> (usize, usize) {
        let first = self.phys_to_vis(turn.start_row);
        if turn.folded {
            (first, first)
        } else {
            let last = self.phys_to_vis(turn.end_row);
            (first, last.max(first))
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ResolvedTurnBounds {
    pub(super) start_row: usize,
    pub(super) input_start: Option<(usize, usize)>,
    pub(super) output_start: Option<(usize, usize)>,
    pub(super) end_point: (usize, usize),
    pub(super) end_row: usize,
    pub(super) output_lines: usize,
}

impl SemanticTurnTracker {
    /// Build a compact `VisualProjection` collapsing folded turns into single summary rows.
    pub(crate) fn visual_projection(&self, terminal: &Terminal) -> VisualProjection {
        let total_physical_rows = effective_physical_rows(terminal);
        let cursor = screen_cursor_pos(terminal);

        let mut folded_turns: Vec<(&TrackedTurn, usize, ResolvedTurnBounds)> = Vec::new();
        for (turn_index, turn) in self.live_turns_iter().enumerate() {
            if !turn.folded {
                continue;
            }
            if let Some(bounds) = resolve_turn_bounds(turn, cursor)
                && bounds.start_row < total_physical_rows
            {
                folded_turns.push((turn, turn_index, bounds));
            }
        }

        if folded_turns.is_empty() {
            let segments = if total_physical_rows > 0 {
                vec![VisualSegment::Unfolded {
                    vis_start: 0,
                    phys_start: 0,
                    len: total_physical_rows,
                }]
            } else {
                Vec::new()
            };
            return VisualProjection {
                segments,
                total_visual_rows: total_physical_rows,
                total_physical_rows,
                has_folds: false,
            };
        }

        folded_turns.sort_by_key(|(_, _, bounds)| bounds.start_row);

        let mut segments =
            Vec::with_capacity(folded_turns.len().saturating_mul(2).saturating_add(1));
        let mut phys_cursor = 0usize;
        let mut vis_cursor = 0usize;

        for (turn, turn_index, bounds) in folded_turns {
            let clamped_start = bounds.start_row.min(total_physical_rows.saturating_sub(1));
            let clamped_end = bounds
                .end_row
                .max(clamped_start)
                .min(total_physical_rows.saturating_sub(1));

            if clamped_start < phys_cursor {
                // Skip overlapping fold range defensively.
                continue;
            }
            if clamped_start > phys_cursor {
                let len = clamped_start.saturating_sub(phys_cursor);
                segments.push(VisualSegment::Unfolded {
                    vis_start: vis_cursor,
                    phys_start: phys_cursor,
                    len,
                });
                vis_cursor = vis_cursor.saturating_add(len);
            }

            segments.push(VisualSegment::Folded {
                vis_row: vis_cursor,
                turn_id: turn.id,
                turn_index,
                phys_start: clamped_start,
                phys_end: clamped_end,
                output_lines: bounds.output_lines,
                command: turn.command.clone(),
                exit_code: turn.exit_code,
                running: !turn.ended,
            });
            vis_cursor = vis_cursor.saturating_add(1);
            phys_cursor = clamped_end.saturating_add(1);
        }

        if phys_cursor < total_physical_rows {
            let len = total_physical_rows.saturating_sub(phys_cursor);
            segments.push(VisualSegment::Unfolded {
                vis_start: vis_cursor,
                phys_start: phys_cursor,
                len,
            });
            vis_cursor = vis_cursor.saturating_add(len);
        }

        VisualProjection {
            segments,
            total_visual_rows: vis_cursor,
            total_physical_rows,
            has_folds: true,
        }
    }
}

/// Resolve the top visual row index when one or more turns are folded.
pub(crate) fn resolve_visual_viewport_top(
    projection: &VisualProjection,
    terminal: &Terminal,
    vp_rows: usize,
    folded_scroll_offset: Option<usize>,
) -> usize {
    let max_top = projection.total_visual_rows().saturating_sub(vp_rows);
    match folded_scroll_offset {
        Some(offset) => offset.min(max_top),
        None => {
            if terminal.viewport_active().unwrap_or(true) {
                max_top
            } else {
                let phys_top = terminal_viewport_y(terminal);
                projection.phys_to_vis(phys_top).min(max_top)
            }
        }
    }
}

pub(super) fn active_cursor_coord(terminal: &Terminal) -> Option<(u16, u32)> {
    let cur = terminal.cursor().ok()?;
    Some((cur.x, u32::from(cur.y)))
}

pub(super) fn screen_cursor_pos(terminal: &Terminal) -> (usize, usize) {
    let base = terminal.scrollback_rows().unwrap_or(0);
    match terminal.cursor() {
        Ok(cur) => (usize::from(cur.x), base.saturating_add(usize::from(cur.y))),
        Err(_) => (0, base),
    }
}

pub(super) fn terminal_viewport_y(terminal: &Terminal) -> usize {
    terminal
        .scrollbar()
        .ok()
        .and_then(|sb| usize::try_from(sb.offset).ok())
        .unwrap_or(0)
}

pub(super) fn effective_physical_rows(terminal: &Terminal) -> usize {
    let total = terminal.total_rows().unwrap_or(0);
    let sb_total = terminal
        .scrollbar()
        .ok()
        .and_then(|sb| usize::try_from(sb.total).ok())
        .unwrap_or(0);
    total.max(sb_total)
}

pub(super) fn resolve_turn_bounds(
    turn: &TrackedTurn,
    screen_cursor: (usize, usize),
) -> Option<ResolvedTurnBounds> {
    let prompt_pt = turn.prompt_start.point(PointTag::Screen)?;
    let start_row = prompt_pt.y as usize;

    let input_start = turn
        .input_start
        .as_ref()
        .and_then(|r| r.point(PointTag::Screen))
        .map(|p| (usize::from(p.x), p.y as usize));

    let output_start = turn
        .output_start
        .as_ref()
        .and_then(|r| r.point(PointTag::Screen))
        .map(|p| (usize::from(p.x), p.y as usize));

    let end_point = if turn.ended {
        if let Some(end_pt) = turn
            .command_end
            .as_ref()
            .and_then(|r| r.point(PointTag::Screen))
        {
            (usize::from(end_pt.x), end_pt.y as usize)
        } else {
            (0, start_row.saturating_add(1))
        }
    } else {
        screen_cursor
    };

    let (end_x, end_y) = end_point;
    let end_row = start_row.max(if end_x == 0 {
        end_y.saturating_sub(1)
    } else {
        end_y
    });

    let output_lines = match output_start {
        Some((out_x, out_y)) => {
            if end_y < out_y || (end_y == out_y && end_x <= out_x) {
                0
            } else if end_x == 0 {
                end_y.saturating_sub(out_y)
            } else {
                end_y.saturating_sub(out_y).saturating_add(1)
            }
        }
        None => 0,
    };

    Some(ResolvedTurnBounds {
        start_row,
        input_start,
        output_start,
        end_point,
        end_row,
        output_lines,
    })
}
