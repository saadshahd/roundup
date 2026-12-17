use ghostty_vt::{
    CellRef, CursorStyle as VtCursorStyle, Dirty, PointCoord, PointTag, RenderState, Rgb,
    StyleColor, Terminal, UnderlineStyle, Wide,
};
use gpu_renderer::{
    CellFlags, CellText, CursorState, CursorStyle, FrameSnapshot, RenderCell, RenderRow, Rgba,
    ThemePalette, TurnGutterMark,
};

use crate::EngineError;
use crate::turns_ux::SemanticTurnTracker;
use crate::turns_ux::projection::{VisualProjection, VisualRow, resolve_visual_viewport_top};

pub struct FrameBridge {
    state: RenderState,
    cache: Vec<RenderRow>,
}

fn rgba(color: Rgb) -> Rgba {
    Rgba::rgb(color.r, color.g, color.b)
}

fn style_color(color: StyleColor, palette: &[Rgb]) -> Option<Rgba> {
    match color {
        StyleColor::Rgb(rgb) => Some(rgba(rgb)),
        StyleColor::Palette(index) => palette.get(usize::from(index)).copied().map(rgba),
    }
}

fn convert_cell(cell: &CellRef<'_>, theme: &ThemePalette, palette: &[Rgb]) -> RenderCell {
    let style = cell.style;
    let mut flags = CellFlags::empty();
    flags.set(CellFlags::BOLD, style.bold);
    flags.set(CellFlags::ITALIC, style.italic);
    flags.set(CellFlags::DIM, style.faint);
    flags.set(CellFlags::STRIKETHROUGH, style.strikethrough);
    flags.set(CellFlags::INVERSE, style.inverse);
    flags.set(CellFlags::WIDE, cell.wide == Wide::Wide);
    flags.set(
        CellFlags::WIDE_SPACER,
        matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead),
    );
    flags.set(CellFlags::SELECTED, cell.selected);
    flags.insert(match style.underline {
        UnderlineStyle::None => CellFlags::empty(),
        UnderlineStyle::Single => CellFlags::UNDERLINE,
        UnderlineStyle::Double => CellFlags::DOUBLE_UNDERLINE,
        UnderlineStyle::Curly => CellFlags::CURLY_UNDERLINE,
        UnderlineStyle::Dotted => CellFlags::DOTTED_UNDERLINE,
        UnderlineStyle::Dashed => CellFlags::DASHED_UNDERLINE,
    });
    let text = if style.invisible {
        CellText::Empty
    } else {
        CellText::from_grapheme(cell.text)
    };
    RenderCell {
        text,
        fg: cell.fg.map_or(theme.fg, rgba),
        bg: cell.bg.map_or(theme.bg, rgba),
        underline_color: style
            .underline_color
            .and_then(|color| style_color(color, palette)),
        flags,
    }
}

fn text_row(text: &str, cols: usize, fg: Rgba, bg: Rgba) -> RenderRow {
    let mut cells: Vec<RenderCell> = text
        .chars()
        .take(cols)
        .map(|ch| RenderCell::from_char(ch, fg, bg))
        .collect();
    cells.resize(cols, RenderCell::blank(fg, bg));
    RenderRow {
        row_id: [0, 0],
        dirty: true,
        cells,
    }
}

fn plain_screen_row(
    terminal: &Terminal,
    row: usize,
    cols: usize,
    theme: &ThemePalette,
) -> RenderRow {
    let mut line = String::new();
    for col in 0..cols {
        let coord = match (u16::try_from(col), u32::try_from(row)) {
            (Ok(x), Ok(y)) => PointCoord { x, y },
            _ => break,
        };
        let text = terminal
            .cell_graphemes_at(PointTag::Screen, coord)
            .unwrap_or_default();
        line.push_str(if text.is_empty() { " " } else { &text });
    }
    text_row(&line, cols, theme.fg, theme.bg)
}

fn fold_summary(row: &VisualRow) -> String {
    match row {
        VisualRow::Screen { .. } => String::new(),
        VisualRow::FoldedTurn {
            output_lines,
            command,
            exit_code,
            running,
            ..
        } => {
            let command = command.as_deref().unwrap_or("");
            let status = match (running, exit_code) {
                (true, _) => " running".to_owned(),
                (false, Some(code)) if *code != 0 => format!(" exit {code}"),
                _ => String::new(),
            };
            format!("▸ {command} · {output_lines} lines{status}")
        }
    }
}

fn cursor_style(style: VtCursorStyle) -> CursorStyle {
    match style {
        VtCursorStyle::Bar => CursorStyle::Bar,
        VtCursorStyle::Block => CursorStyle::Block,
        VtCursorStyle::Underline => CursorStyle::Underline,
        VtCursorStyle::BlockHollow => CursorStyle::Hollow,
    }
}

impl FrameBridge {
    pub fn new() -> Result<Self, EngineError> {
        Ok(Self {
            state: RenderState::new()?,
            cache: Vec::new(),
        })
    }

    pub fn snapshot(
        &mut self,
        terminal: &Terminal,
        theme: &ThemePalette,
        tracker: &SemanticTurnTracker,
    ) -> Result<FrameSnapshot, EngineError> {
        self.state.update(terminal)?;
        let dirty_level = self.state.dirty();
        let cols = terminal.cols()?;
        let rows = terminal.rows()?;
        let palette = self.state.colors()?.palette;
        let cursor = self.state.cursor()?;

        let reuse = dirty_level != Dirty::Full && self.cache.len() == usize::from(rows);
        let mut fresh: Vec<RenderRow> = Vec::with_capacity(usize::from(rows));
        {
            let cache = &self.cache;
            self.state.visit_rows(|meta, cells| {
                let index = fresh.len();
                let id = meta.id.bits();
                if reuse
                    && !meta.dirty
                    && let Some(cached) = cache.get(index)
                    && cached.row_id == id
                {
                    fresh.push(RenderRow {
                        dirty: false,
                        ..cached.clone()
                    });
                    return;
                }
                let mut row_cells = Vec::with_capacity(usize::from(cols));
                cells.for_each_cell(|cell| {
                    row_cells.push(convert_cell(&cell, theme, &palette));
                });
                fresh.push(RenderRow {
                    row_id: id,
                    dirty: true,
                    cells: row_cells,
                });
            })?;
        }
        self.state.clean()?;
        self.cache.clone_from(&fresh);

        let viewport_top = terminal
            .scrollbar()
            .ok()
            .and_then(|bar| usize::try_from(bar.offset).ok())
            .unwrap_or(0);
        let turns = tracker.semantic_turns(terminal);
        let folded = tracker.has_folded_turns();
        let projection: Option<VisualProjection> =
            folded.then(|| tracker.visual_projection(terminal));
        let window = usize::from(rows);
        let vis_top = match &projection {
            Some(projection) => resolve_visual_viewport_top(projection, terminal, window, None),
            None => viewport_top,
        };
        let to_visual = |phys: usize| match &projection {
            Some(projection) => projection.phys_to_vis(phys),
            None => phys,
        };

        let rows_data = match &projection {
            Some(projection) => (vis_top..vis_top.saturating_add(window))
                .map(|vis| match projection.row_at(vis) {
                    Some(VisualRow::Screen { screen_row }) => screen_row
                        .checked_sub(viewport_top)
                        .and_then(|local| fresh.get(local))
                        .map_or_else(
                            || plain_screen_row(terminal, screen_row, usize::from(cols), theme),
                            |row| RenderRow {
                                dirty: true,
                                ..row.clone()
                            },
                        ),
                    Some(folded_row) => text_row(
                        &fold_summary(&folded_row),
                        usize::from(cols),
                        theme.fg,
                        theme.bg,
                    ),
                    None => text_row("", usize::from(cols), theme.fg, theme.bg),
                })
                .collect(),
            None => fresh,
        };

        let cursor_state = cursor.map_or_else(
            || CursorState {
                color: theme.cursor,
                ..CursorState::default()
            },
            |cursor| {
                let phys = viewport_top.saturating_add(usize::from(cursor.y));
                let local = to_visual(phys).checked_sub(vis_top);
                CursorState {
                    col: cursor.x,
                    row: local.and_then(|row| u16::try_from(row).ok()).unwrap_or(0),
                    style: cursor_style(cursor.style),
                    visible: cursor.visible && local.is_some_and(|row| row < window),
                    color: theme.cursor,
                }
            },
        );

        let gutter_marks = turns
            .iter()
            .filter_map(|turn| {
                let (first, last) = match &projection {
                    Some(projection) => projection.turn_visual_span(turn),
                    None => (turn.start_row, turn.end_row),
                };
                if last < vis_top || first >= vis_top.saturating_add(window) {
                    return None;
                }
                let color = match (turn.running, turn.exit_code) {
                    (true, _) => theme.cursor,
                    (false, Some(code)) if code != 0 => theme.ansi.get(1).copied()?,
                    _ => theme.ansi.get(2).copied()?,
                };
                Some(TurnGutterMark {
                    start_row: u16::try_from(first.saturating_sub(vis_top)).ok()?,
                    end_row: u16::try_from(
                        last.min(vis_top.saturating_add(window).saturating_sub(1))
                            .saturating_sub(vis_top),
                    )
                    .ok()?,
                    color,
                    selected: false,
                })
            })
            .collect();

        Ok(FrameSnapshot {
            cols,
            rows,
            dirty: dirty_level != Dirty::False || folded,
            theme: theme.clone(),
            rows_data,
            cursor: cursor_state,
            images: Vec::new(),
            placements: Vec::new(),
            gutter_marks,
        })
    }
}
