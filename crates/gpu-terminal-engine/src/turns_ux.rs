//! Reflow-safe Semantic Turn Engine backed by `ghostty_vt::TrackedGridRef`.
//!
//! Tracks OSC 133 (`A`, `B`, `C`, `D`), OSC 7 (`cwd`), and OSC 7501 program status
//! with live `TrackedGridRef` anchors so every turn's coordinates and extracted output
//! stay exact across scrollback growth, pruning, and arbitrary column reflow.
//!
//! The four deep semantic turn UX primitives live beside this core:
//! `projection` (fold-aware viewport mapping), `view` (sticky header + minimap),
//! and `text` (exact logical output extraction).

use ghostty_vt::{
    PointCoord, PointTag, PromptKind, SemanticPromptEvent, SemanticPromptKind, Terminal,
    TrackedGridRef,
};
use gpu_terminal_host::contract::TurnRow;
use gpu_terminal_host::turns::{SelectRange, directory_of};
use serde::{Deserialize, Serialize};

use crate::backend::events::ProgramStatusEvent;
use crate::turns_ux::projection::{active_cursor_coord, resolve_turn_bounds, screen_cursor_pos};
use crate::turns_ux::text::extract_command_text;

pub(crate) mod projection;
mod text;
pub(crate) mod view;

/// Live resolved snapshot of a tracked semantic command turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticTurn {
    pub turn_index: usize,
    pub start_row: usize,
    pub input_start_row: Option<usize>,
    pub output_start_row: Option<usize>,
    pub end_row: usize,
    pub command: Option<String>,
    pub cwd: Option<String>,
    pub exit_code: Option<i64>,
    pub running: bool,
    pub program_status: Option<ProgramStatusEvent>,
    pub output_lines: usize,
    pub folded: bool,
}

struct TrackedTurn {
    id: u64,
    prompt_start: TrackedGridRef,
    input_start: Option<TrackedGridRef>,
    output_start: Option<TrackedGridRef>,
    command_end: Option<TrackedGridRef>,
    exit_code: Option<i64>,
    ended: bool,
    cwd: Option<String>,
    command: Option<String>,
    program_status: Option<ProgramStatusEvent>,
    folded: bool,
}

/// Reflow-safe semantic turn tracker backed by `ghostty_vt::TrackedGridRef`.
#[derive(Default)]
pub struct SemanticTurnTracker {
    turns: Vec<TrackedTurn>,
    next_id: u64,
    cwd: Option<String>,
    anchor_id: Option<u64>,
}

impl SemanticTurnTracker {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an OSC 7 working directory update (`file://host/path`).
    /// Non-`file://` URLs retain the previous working directory.
    pub fn record_osc7(&mut self, raw_pwd: &str) {
        if let Some(decoded) = directory_of(raw_pwd) {
            self.cwd = Some(decoded);
        }
    }

    /// Record an OSC 7501 program status event onto the currently active (running) turn.
    pub fn record_program_status(&mut self, status: &ProgramStatusEvent) {
        let Some(turn) = self.open_turn_mut() else {
            return;
        };
        if status.state == "clear" {
            turn.program_status = None;
        } else {
            turn.program_status = Some(status.clone());
        }
    }

    /// Apply a live OSC 133 `SemanticPromptEvent`, pinning `TrackedGridRef`s at the exact cursor.
    pub fn apply_semantic_prompt(&mut self, terminal: &Terminal, event: &SemanticPromptEvent) {
        self.prune_evicted();
        let Some((cur_x, cur_y)) = active_cursor_coord(terminal) else {
            return;
        };

        match event.kind {
            SemanticPromptKind::PromptStart => {
                if event.prompt_kind != PromptKind::Primary {
                    return;
                }
                // A prompt printed while an earlier command is still running closes it without exit code.
                if let Some(prev) = self.open_turn_mut() {
                    prev.command_end = terminal
                        .tracked_grid_ref(PointTag::Active, PointCoord { x: cur_x, y: cur_y })
                        .ok();
                    prev.ended = true;
                }
                let Ok(prompt_ref) = terminal
                    .tracked_grid_ref(PointTag::Active, PointCoord { x: cur_x, y: cur_y })
                else {
                    return;
                };
                self.next_id = self.next_id.saturating_add(1);
                self.turns.push(TrackedTurn {
                    id: self.next_id,
                    prompt_start: prompt_ref,
                    input_start: None,
                    output_start: None,
                    command_end: None,
                    exit_code: None,
                    ended: false,
                    cwd: self.cwd.clone(),
                    command: None,
                    program_status: None,
                    folded: false,
                });
            }
            SemanticPromptKind::InputStart => {
                if let Some(turn) = self.open_turn_mut() {
                    turn.input_start = terminal
                        .tracked_grid_ref(PointTag::Active, PointCoord { x: cur_x, y: cur_y })
                        .ok();
                }
            }
            SemanticPromptKind::OutputStart => {
                let screen_cursor = screen_cursor_pos(terminal);
                let cwd = self.cwd.clone();
                if let Some(turn) = self.open_turn_mut() {
                    let cmd = if !event.command.trim().is_empty() {
                        Some(event.command.trim().to_owned())
                    } else if let Some(input_pt) = turn
                        .input_start
                        .as_ref()
                        .and_then(|r| r.point(PointTag::Screen))
                    {
                        extract_command_text(
                            terminal,
                            (usize::from(input_pt.x), input_pt.y as usize),
                            screen_cursor,
                        )
                    } else {
                        None
                    };
                    turn.cwd = cwd.or_else(|| turn.cwd.clone());
                    turn.command = cmd;
                    turn.output_start = terminal
                        .tracked_grid_ref(PointTag::Active, PointCoord { x: cur_x, y: cur_y })
                        .ok();
                }
            }
            SemanticPromptKind::CommandEnd => {
                if let Some(turn) = self.open_turn_mut() {
                    turn.command_end = terminal
                        .tracked_grid_ref(PointTag::Active, PointCoord { x: cur_x, y: cur_y })
                        .ok();
                    turn.exit_code = event.exit_code.map(i64::from);
                    turn.ended = true;
                }
            }
        }
    }

    /// Drop turns whose prompt anchor was evicted from scrollback history.
    pub fn prune_evicted(&mut self) {
        self.turns.retain(|t| {
            t.prompt_start.has_value() && t.prompt_start.point(PointTag::Screen).is_some()
        });
        if let Some(anchor) = self.anchor_id
            && !self.turns.iter().any(|t| t.id == anchor)
        {
            self.anchor_id = None;
        }
    }

    /// Whether any live turn is currently folded.
    #[must_use]
    pub fn has_folded_turns(&self) -> bool {
        self.turns.iter().any(|t| {
            t.folded
                && t.prompt_start.has_value()
                && t.prompt_start.point(PointTag::Screen).is_some()
        })
    }

    /// Toggle folded state of turn `turn_index` and return its new folded state.
    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
        self.prune_evicted();
        let Some(turn) = self.turns.get_mut(turn_index) else {
            return false;
        };
        turn.folded = !turn.folded;
        turn.folded
    }

    /// Explicitly set the folded state of turn `turn_index`.
    pub fn set_turn_folded(&mut self, turn_index: usize, folded: bool) {
        self.prune_evicted();
        if let Some(turn) = self.turns.get_mut(turn_index) {
            turn.folded = folded;
        }
    }

    /// Return sorted indices of all currently folded turns.
    #[must_use]
    pub fn folded_turns(&self) -> Vec<usize> {
        self.live_turns_iter()
            .enumerate()
            .filter_map(|(idx, turn)| turn.folded.then_some(idx))
            .collect()
    }

    /// Wave 1/2A compatible `TurnRow` list resolved live from `TrackedGridRef`s.
    #[must_use]
    pub fn rows(&self, terminal: &Terminal) -> Vec<TurnRow> {
        self.semantic_turns(terminal)
            .into_iter()
            .map(|t| TurnRow {
                first: t.start_row,
                last: t.end_row,
                exit: t.exit_code,
                cwd: t.cwd,
                command: t.command,
            })
            .collect()
    }

    /// Rich live snapshots of all tracked turns, oldest first.
    #[must_use]
    pub fn semantic_turns(&self, terminal: &Terminal) -> Vec<SemanticTurn> {
        let cursor = screen_cursor_pos(terminal);
        self.live_turns_iter()
            .enumerate()
            .filter_map(|(turn_index, turn)| {
                let bounds = resolve_turn_bounds(turn, cursor)?;
                Some(SemanticTurn {
                    turn_index,
                    start_row: bounds.start_row,
                    input_start_row: bounds.input_start.map(|(_, y)| y),
                    output_start_row: bounds.output_start.map(|(_, y)| y),
                    end_row: bounds.end_row,
                    command: turn.command.clone(),
                    cwd: turn.cwd.clone(),
                    exit_code: turn.exit_code,
                    running: !turn.ended,
                    program_status: turn.program_status.clone(),
                    output_lines: bounds.output_lines,
                    folded: turn.folded,
                })
            })
            .collect()
    }

    /// Resolve a turn's live `start_row` (for `jump_to_turn`).
    #[must_use]
    pub fn turn_start_row(&self, turn_index: usize) -> Option<usize> {
        let turn = self.live_turns_iter().nth(turn_index)?;
        let pt = turn.prompt_start.point(PointTag::Screen)?;
        Some(pt.y as usize)
    }

    /// Select Turn `index` (or extend from the anchor turn) using live `TrackedGridRef` rows.
    pub fn select_turn(
        &mut self,
        index: usize,
        extend: bool,
        terminal: &Terminal,
    ) -> Option<SelectRange> {
        self.prune_evicted();
        let target_id = self.turns.get(index)?.id;
        let base_idx = if extend {
            self.anchor_id
                .and_then(|aid| self.turns.iter().position(|t| t.id == aid))
                .unwrap_or(index)
        } else {
            index
        };
        let (from, to) = if base_idx < index {
            (base_idx, index)
        } else {
            (index, base_idx)
        };
        let cursor = screen_cursor_pos(terminal);
        let first_turn = self.turns.get(from)?;
        let last_turn = self.turns.get(to)?;
        let first_bounds = resolve_turn_bounds(first_turn, cursor)?;
        let last_bounds = resolve_turn_bounds(last_turn, cursor)?;

        self.anchor_id = Some(if extend {
            self.turns
                .get(base_idx)
                .map_or(target_id, |t| t.id)
        } else {
            target_id
        });

        Some(SelectRange {
            first_row: first_bounds.start_row,
            last_row: last_bounds.end_row,
        })
    }

    fn open_turn_mut(&mut self) -> Option<&mut TrackedTurn> {
        let last = self.turns.last_mut()?;
        (!last.ended).then_some(last)
    }

    fn live_turns_iter(&self) -> impl Iterator<Item = &TrackedTurn> {
        self.turns.iter().filter(|t| {
            t.prompt_start.has_value() && t.prompt_start.point(PointTag::Screen).is_some()
        })
    }
}
