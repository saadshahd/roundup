use std::sync::Arc;

use ghostty_vt::{Cursor, Dirty, PointCoord, PointTag, RenderState, RowMeta, Terminal};

use super::row::{Edges, Links, Row};

pub(super) struct Board {
    state: RenderState,
    rows: Vec<Drawn>,
}

struct Drawn {
    row: Arc<Row>,
    links: Links,
    joined: bool,
    wraps: bool,
    stale: bool,
}

impl Board {
    pub(super) fn new() -> Result<Self, ghostty_vt::Error> {
        Ok(Self {
            state: RenderState::new()?,
            rows: Vec::new(),
        })
    }

    pub(super) fn forget(&mut self) -> Result<(), ghostty_vt::Error> {
        self.state = RenderState::new()?;
        Ok(())
    }

    pub(super) fn note(&mut self, terminal: &Terminal) -> Result<(), ghostty_vt::Error> {
        self.state.update(terminal)
    }

    pub(super) fn read(&mut self, terminal: &Terminal) -> Result<(), ghostty_vt::Error> {
        self.state.update(terminal)?;
        let (cols, rows) = (terminal.cols()?, terminal.rows()?);
        self.rows.resize_with(usize::from(rows), Drawn::default);
        let all = self.state.dirty() == Dirty::Full;
        let mut joined = false;
        self.state.visit_rows(|meta, _| {
            let Some((y, drawn)) = drawn_at(&mut self.rows, meta) else {
                return;
            };
            let flag = |read: fn(&Terminal, PointTag, u32) -> Result<bool, ghostty_vt::Error>| {
                read(terminal, PointTag::Viewport, y).unwrap_or(false)
            };
            let wraps = y + 1 < u32::from(rows) && flag(Terminal::row_wrapped);
            let changed = all || meta.dirty;
            if changed {
                drawn.links = if flag(Terminal::row_may_have_hyperlinks) {
                    links(terminal, cols, y)
                } else {
                    Links::new()
                };
            }
            drawn.stale |= changed || (drawn.wraps, drawn.joined) != (wraps, joined);
            drawn.wraps = wraps;
            drawn.joined = std::mem::replace(&mut joined, wraps);
        })
    }

    pub(super) fn draw(&mut self, cols: u16) -> Result<Vec<Arc<Row>>, ghostty_vt::Error> {
        self.state.visit_rows(|meta, cells| {
            if let Some((_, drawn)) = drawn_at(&mut self.rows, meta)
                && std::mem::take(&mut drawn.stale)
            {
                let edges = Edges {
                    cols,
                    joined: drawn.joined,
                    wraps: drawn.wraps,
                };
                let row = Row::encode(cells, &drawn.links, &edges);
                if *drawn.row != row {
                    drawn.row = Arc::new(row);
                }
            }
        })?;
        self.state.clean()?;
        Ok(self
            .rows
            .iter()
            .map(|drawn| Arc::clone(&drawn.row))
            .collect())
    }

    pub(super) fn cursor(&self) -> Result<Option<Cursor>, ghostty_vt::Error> {
        self.state.cursor()
    }
}

impl Default for Drawn {
    fn default() -> Self {
        Self {
            row: Arc::default(),
            links: Links::new(),
            joined: false,
            wraps: false,
            stale: true,
        }
    }
}

fn drawn_at(rows: &mut [Drawn], meta: RowMeta) -> Option<(u32, &mut Drawn)> {
    let y = u32::try_from(meta.viewport_y).ok()?;
    Some((y, rows.get_mut(usize::try_from(y).ok()?)?))
}

fn links(terminal: &Terminal, cols: u16, y: u32) -> Links {
    (0..cols)
        .map(|x| {
            terminal
                .hyperlink_at(PointTag::Viewport, PointCoord { x, y })
                .ok()
                .flatten()
        })
        .collect()
}
