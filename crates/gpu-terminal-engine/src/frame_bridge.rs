use ghostty_vt::{
    CellRef, CursorStyle as VtCursorStyle, Dirty, ImageFormat, ImagePlacement, PointCoord,
    PointTag, Rgb, StyleColor, Terminal, UnderlineStyle, Wide,
};
use gpu_renderer::{
    CellFlags, CellText, CursorState, CursorStyle, FrameSnapshot, KittyImage, KittyPlacement,
    RenderCell, RenderRow, Rgba, ThemePalette, TurnGutterMark,
};

use unicode_width::UnicodeWidthChar;

use crate::EngineError;
use crate::render_hold::SettledScreen;
use crate::turns_ux::SemanticTurnTracker;
use crate::turns_ux::projection::{VisualProjection, VisualRow, resolve_visual_viewport_top};

pub struct FrameBridge {
    capture: SettledScreen,
    cache: Vec<RenderRow>,
    preedit: String,
    content_dirty: bool,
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
        cells: cells.into(),
    }
}

fn overlay_preedit(
    rows: &mut [RenderRow],
    row: usize,
    start: usize,
    text: &str,
    theme: &ThemePalette,
) -> usize {
    let Some(line) = rows.get_mut(row) else {
        return 0;
    };
    let mut col = start;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if width == 0 || col + width > line.cells.len() {
            continue;
        }
        let mut cell = RenderCell::from_char(ch, theme.fg, theme.bg);
        cell.flags.insert(CellFlags::UNDERLINE);
        if width == 2 {
            cell.flags.insert(CellFlags::WIDE);
        }
        if let Some(slot) = std::sync::Arc::make_mut(&mut line.cells).get_mut(col) {
            *slot = cell;
        }
        if width == 2 {
            let mut spacer = RenderCell::blank(theme.fg, theme.bg);
            spacer.flags.insert(CellFlags::WIDE_SPACER);
            if let Some(slot) = std::sync::Arc::make_mut(&mut line.cells).get_mut(col + 1) {
                *slot = spacer;
            }
        }
        col += width;
    }
    line.dirty = true;
    col - start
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

fn to_rgba(format: ImageFormat, pixels: &[u8]) -> Vec<u8> {
    match format {
        ImageFormat::Rgba => pixels.to_vec(),
        ImageFormat::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        ImageFormat::GrayAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        ImageFormat::Gray => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
    }
}

fn kitty_frame(
    terminal: &mut Terminal,
    placements: &[ImagePlacement],
) -> (Vec<KittyImage>, Vec<KittyPlacement>) {
    let mut images: Vec<KittyImage> = Vec::new();
    let mut out = Vec::new();
    let Ok(Some(graphics)) = terminal.kitty_graphics() else {
        return (images, out);
    };
    for placement in placements {
        let (Ok(col), Ok(row), Ok(cols), Ok(rows)) = (
            u16::try_from(placement.viewport_col),
            u16::try_from(placement.viewport_row),
            u16::try_from(placement.grid_cols),
            u16::try_from(placement.grid_rows),
        ) else {
            continue;
        };
        if !images.iter().any(|image| image.id == placement.image_id) {
            let Some(image) = graphics.image(placement.image_id) else {
                continue;
            };
            let Some(pixels) = image.pixels.as_deref() else {
                continue;
            };
            images.push(KittyImage {
                id: image.id,
                width: image.width,
                height: image.height,
                rgba: to_rgba(image.format, pixels),
            });
        }
        let has_source = placement.source_width > 0 && placement.source_height > 0;
        out.push(KittyPlacement {
            image_id: placement.image_id,
            col,
            row,
            cols,
            rows,
            z_index: placement.z,
            src_rect: has_source.then_some([
                placement.source_x,
                placement.source_y,
                placement.source_width,
                placement.source_height,
            ]),
        });
    }
    (images, out)
}

fn cursor_style(style: VtCursorStyle) -> CursorStyle {
    match style {
        VtCursorStyle::Bar => CursorStyle::Bar,
        VtCursorStyle::Block => CursorStyle::Block,
        VtCursorStyle::Underline => CursorStyle::Underline,
        VtCursorStyle::BlockHollow => CursorStyle::Hollow,
    }
}

fn turn_gutter_marks(
    turns: &[crate::turns_ux::SemanticTurn],
    projection: Option<&VisualProjection>,
    vis_top: usize,
    window: usize,
    theme: &ThemePalette,
) -> Vec<TurnGutterMark> {
    turns
        .iter()
        .filter_map(|turn| {
            let (first, last) = match projection {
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
        .collect()
}

impl FrameBridge {
    pub fn new() -> Result<Self, EngineError> {
        Ok(Self {
            capture: SettledScreen::new()?,
            cache: Vec::new(),
            preedit: String::new(),
            content_dirty: true,
        })
    }

    pub(crate) fn capture(&self) -> &SettledScreen {
        &self.capture
    }

    pub(crate) fn mark_content_dirty(&mut self) {
        self.content_dirty = true;
    }

    pub(crate) fn cursor_blinks(&self) -> bool {
        self.preedit.is_empty() && self.capture.cursor_blinks()
    }

    pub(crate) fn set_preedit(&mut self, text: &str) {
        if self.preedit != text {
            self.preedit.clear();
            self.preedit.push_str(text);
            self.cache.clear();
            self.content_dirty = true;
        }
    }

    pub fn snapshot(
        &mut self,
        terminal: &mut Terminal,
        theme: &ThemePalette,
        tracker: &SemanticTurnTracker,
    ) -> Result<FrameSnapshot, EngineError> {
        self.build_snapshot(terminal, theme, tracker, false)
    }

    pub(crate) fn snapshot_with_gutter(
        &mut self,
        terminal: &mut Terminal,
        theme: &ThemePalette,
        tracker: &SemanticTurnTracker,
    ) -> Result<FrameSnapshot, EngineError> {
        self.build_snapshot(terminal, theme, tracker, true)
    }

    fn build_snapshot(
        &mut self,
        terminal: &mut Terminal,
        theme: &ThemePalette,
        tracker: &SemanticTurnTracker,
        include_gutter: bool,
    ) -> Result<FrameSnapshot, EngineError> {
        let capture = self.capture.clone();
        let mut captured = capture.lock();
        let on_hold = captured.refresh(terminal)?;
        let state = &mut captured.state;
        let dirty_level = state.dirty();
        let cols = terminal.cols()?;
        let rows = terminal.rows()?;
        let palette = state.colors()?.palette;
        let cursor = state.cursor()?;
        let folded = tracker.has_folded_turns();

        let scroll_reuse = !self.content_dirty
            && !folded
            && self.preedit.is_empty()
            && self.cache.len() == usize::from(rows)
            && self
                .cache
                .first()
                .is_some_and(|row| row.cells.len() == usize::from(cols));
        let index_reuse = dirty_level != Dirty::Full && self.cache.len() == usize::from(rows);
        let mut fresh: Vec<RenderRow> = Vec::with_capacity(usize::from(rows));
        {
            let cache = &self.cache;
            state.visit_rows(|meta, cells| {
                let index = fresh.len();
                let id = meta.id.bits();
                if scroll_reuse && id != [0, 0] {
                    let cached = cache
                        .get(index)
                        .filter(|row| row.row_id == id)
                        .or_else(|| cache.iter().find(|row| row.row_id == id));
                    if let Some(cached) = cached {
                        fresh.push(RenderRow {
                            dirty: false,
                            ..cached.clone()
                        });
                        return;
                    }
                } else if index_reuse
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
                let mut row_cells: Vec<RenderCell> = Vec::with_capacity(usize::from(cols));
                cells.for_each_cell(|cell| {
                    let mut converted = convert_cell(&cell, theme, &palette);
                    if cell.wide == Wide::SpacerTail
                        && let Some(lead) = row_cells.last()
                    {
                        converted.flags.set(
                            CellFlags::SELECTED,
                            lead.flags.contains(CellFlags::SELECTED),
                        );
                    }
                    row_cells.push(converted);
                });
                fresh.push(RenderRow {
                    row_id: id,
                    dirty: true,
                    cells: row_cells.into(),
                });
            })?;
        }
        let placements = state.images()?;
        state.clean()?;
        drop(captured);
        self.cache.clone_from(&fresh);
        self.content_dirty = on_hold || folded || !self.preedit.is_empty();
        let (images, kitty_placements) = kitty_frame(terminal, &placements);
        let terminal: &Terminal = terminal;

        let viewport_top = terminal
            .scrollbar()
            .ok()
            .and_then(|bar| usize::try_from(bar.offset).ok())
            .unwrap_or(0);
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

        let mut rows_data = rows_data;
        let mut cursor_state = cursor_state;
        if !self.preedit.is_empty() && cursor_state.visible {
            let width = overlay_preedit(
                &mut rows_data,
                usize::from(cursor_state.row),
                usize::from(cursor_state.col),
                &self.preedit,
                theme,
            );
            let end = usize::from(cursor_state.col).saturating_add(width);
            cursor_state.col = u16::try_from(end.min(usize::from(cols).saturating_sub(1)))
                .unwrap_or(cursor_state.col);
        }

        let gutter_marks = if include_gutter {
            let turns = tracker.semantic_turns(terminal);
            turn_gutter_marks(&turns, projection.as_ref(), vis_top, window, theme)
        } else {
            Vec::new()
        };

        Ok(FrameSnapshot {
            cols,
            rows,
            dirty: (!scroll_reuse && dirty_level == Dirty::Full) || folded,
            theme: theme.clone(),
            rows_data,
            cursor: cursor_state,
            images,
            placements: kitty_placements,
            gutter_marks,
        })
    }

    pub(crate) fn invalidate(&mut self) {
        self.cache.clear();
        self.content_dirty = true;
    }
}
