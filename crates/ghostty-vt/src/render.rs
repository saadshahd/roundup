//! Render state: a copy of everything needed to draw one frame.

use std::mem::size_of;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::types::{Error, Rgb, Style, Wide, result};

/// Dirty state of a render state after an update.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dirty {
    /// Nothing changed; rendering can be skipped.
    False,
    /// Some rows changed; redraw incrementally.
    Partial,
    /// Global state changed; redraw everything.
    Full,
}

/// The colors of a frame: defaults, optional cursor color, and the palette.
#[derive(Clone, Debug)]
pub struct Colors {
    pub background: Rgb,
    pub foreground: Rgb,
    pub cursor: Option<Rgb>,
    pub palette: Vec<Rgb>,
}

/// Cursor state as seen in the viewport.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cursor {
    /// Cursor viewport x position in cells.
    pub x: u16,
    /// Cursor viewport y position in cells.
    pub y: u16,
    /// The cursor is on the tail of a wide character.
    pub wide_tail: bool,
    /// Whether the cursor is visible per terminal modes.
    pub visible: bool,
    /// Whether the cursor should blink per terminal modes.
    pub blinking: bool,
    /// The cursor is at a password input field.
    pub password_input: bool,
    /// Shape of the cursor.
    pub style: CursorStyle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorStyle {
    Bar,
    Block,
    Underline,
    BlockHollow,
}

impl CursorStyle {
    fn from_raw(raw: ffi::GhosttyCursorStyle) -> Self {
        match raw {
            ffi::GHOSTTY_CURSOR_STYLE_UNDERLINE => Self::Underline,
            ffi::GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW => Self::BlockHollow,
            ffi::GHOSTTY_CURSOR_STYLE_BAR => Self::Bar,
            _ => Self::Block,
        }
    }
}

/// The identity of a row across render state updates.
///
/// Equal when both words are equal; no other comparison is meaningful.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct RowId {
    bits: [u64; 2],
}

impl RowId {
    /// A zeroed id is never valid; usable as "no row".
    pub fn is_none(&self) -> bool {
        self.bits[0] == 0 && self.bits[1] == 0
    }

    /// The opaque 128-bit identity words for downstream render caches.
    pub const fn bits(self) -> [u64; 2] {
        self.bits
    }
}

/// One row of a frame: identity, dirty flag, selection range and cells.
#[derive(Clone, Debug)]
pub struct Row {
    /// Position relative to the top of the viewport; negative for overscan
    /// rows above the viewport.
    pub viewport_y: i32,
    /// Row identity across updates.
    pub id: RowId,
    /// Whether this row requires a redraw.
    pub dirty: bool,
    /// Row-local selected column range, inclusive.
    pub selection: Option<(u16, u16)>,
    pub cells: Vec<Cell>,
}

/// One cell of a row.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The cell's full grapheme cluster as UTF-8; empty for background-only
    /// cells.
    pub text: String,
    /// Total codepoints in the cluster including the base codepoint.
    pub graphemes: u32,
    /// Resolved foreground color; `None` means use the default foreground.
    pub fg: Option<Rgb>,
    /// Resolved background color; `None` means use the default background.
    pub bg: Option<Rgb>,
    pub style: Style,
    pub wide: Wide,
    /// Whether the cell is inside the current selection.
    pub selected: bool,
}

/// One image placement in a frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ImagePlacement {
    pub protocol: ImageProtocol,
    pub image_id: u32,
    /// Changes whenever the image's pixels may have changed.
    pub image_generation: u64,
    pub layer: ImageLayer,
    pub z: i32,
    /// Column of the top-left cell; may be negative for placements that
    /// start left of the viewport.
    pub viewport_col: i32,
    /// Row of the top-left cell; may be negative above the viewport.
    pub viewport_row: i32,
    pub grid_cols: u32,
    pub grid_rows: u32,
    pub cell_offset_x: u32,
    pub cell_offset_y: u32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub source_x: u32,
    pub source_y: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub kitty_placement_id: u32,
    pub kitty_kind: KittyPlacementKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageProtocol {
    Kitty,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageLayer {
    BelowBackground,
    BelowText,
    AboveText,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KittyPlacementKind {
    Virtual,
    Relative,
    Fixed,
}

/// Lightweight row header yielded by [`RenderState::visit_rows`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RowMeta {
    pub viewport_y: i32,
    pub id: RowId,
    pub dirty: bool,
}

/// Zero-allocation borrowed cell view yielded by [`RowCellsIter::for_each_cell`].
#[derive(Clone, Copy, Debug)]
pub struct CellRef<'a> {
    pub text: &'a str,
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub style: Style,
    pub wide: Wide,
    pub selected: bool,
}

/// Streaming cell cursor for a single row during [`RenderState::visit_rows`].
pub struct RowCellsIter {
    raw: ffi::GhosttyRenderStateRowCells,
}

impl RowCellsIter {
    /// Stream every cell of the current row without per-cell heap allocations.
    pub fn for_each_cell(&mut self, mut visit: impl FnMut(CellRef<'_>)) {
        let mut stack = [0_u8; 32];
        let mut heap = Vec::new();
        // SAFETY: `self.raw` is populated for the current row by `visit_rows`.
        while ffi::ghostty_render_state_row_cells_next(self.raw) {
            let mut raw_cell: ffi::GhosttyCell = 0;
            // SAFETY: `out` points to a GhosttyCell (u64).
            result(unsafe {
                ffi::ghostty_render_state_row_cells_get(
                    self.raw,
                    ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
                    (&mut raw_cell as *mut u64).cast(),
                )
            })
            .ok();
            let selected = cells_bool(
                self.raw,
                ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED,
            );

            // Fast path: blank unstyled cell (`raw_cell == 0`).
            if raw_cell == 0 {
                visit(CellRef {
                    text: "",
                    fg: None,
                    bg: None,
                    style: Style::default(),
                    wide: Wide::Narrow,
                    selected,
                });
                continue;
            }

            let mut wide: ffi::GhosttyCellWide = 0;
            // SAFETY: `out` points to the enum output type.
            result(unsafe {
                ffi::ghostty_cell_get(
                    raw_cell,
                    ffi::GHOSTTY_CELL_DATA_WIDE,
                    (&mut wide as *mut i32).cast(),
                )
            })
            .ok();

            let mut style = ffi::GhosttyStyle {
                fg_color: ffi::GhosttyStyleColor {
                    tag: 0,
                    value: unsafe { std::mem::zeroed() },
                },
                bg_color: ffi::GhosttyStyleColor {
                    tag: 0,
                    value: unsafe { std::mem::zeroed() },
                },
                underline_color: ffi::GhosttyStyleColor {
                    tag: 0,
                    value: unsafe { std::mem::zeroed() },
                },
                flags: 0,
                reserved: 0,
            };
            // SAFETY: `out` points to a GhosttyStyle.
            result(unsafe {
                ffi::ghostty_render_state_row_cells_get(
                    self.raw,
                    ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
                    (&mut style as *mut ffi::GhosttyStyle).cast(),
                )
            })
            .ok();

            let fg = cells_color(
                self.raw,
                ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR,
            );
            let bg = cells_color(
                self.raw,
                ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR,
            );

            let mut out = ffi::GhosttyBuffer {
                ptr: stack.as_mut_ptr(),
                cap: stack.len(),
                len: 0,
            };
            // SAFETY: `out` points to our 32-byte stack buffer.
            let code = unsafe {
                ffi::ghostty_render_state_row_cells_get(
                    self.raw,
                    ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
                    (&mut out as *mut ffi::GhosttyBuffer).cast(),
                )
            };
            let text_str: &str = if code == ffi::GHOSTTY_SUCCESS {
                if out.len == 0 {
                    ""
                } else {
                    std::str::from_utf8(stack.get(..out.len).unwrap_or(&[])).unwrap_or("")
                }
            } else if code == ffi::GHOSTTY_OUT_OF_SPACE && out.len > 0 {
                heap.resize(out.len, 0);
                let mut heap_out = ffi::GhosttyBuffer {
                    ptr: heap.as_mut_ptr(),
                    cap: heap.len(),
                    len: 0,
                };
                // SAFETY: `heap_out` points to our owned heap Vec.
                let code2 = unsafe {
                    ffi::ghostty_render_state_row_cells_get(
                        self.raw,
                        ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
                        (&mut heap_out as *mut ffi::GhosttyBuffer).cast(),
                    )
                };
                if code2 == ffi::GHOSTTY_SUCCESS {
                    std::str::from_utf8(heap.get(..heap_out.len).unwrap_or(&[])).unwrap_or("")
                } else {
                    ""
                }
            } else {
                ""
            };

            visit(CellRef {
                text: text_str,
                fg,
                bg,
                style: Style::from_raw(style),
                wide: Wide::from(wide),
                selected,
            });
        }
    }
}

/// An incremental copy of everything needed to draw one frame.
///
/// Update it from a terminal, then read it freely while the terminal keeps
/// working.
pub struct RenderState {
    handle: ffi::GhosttyRenderState,
}

// SAFETY: the C render state owns its own state; moving is safe, use must be
// serialized.
unsafe impl Send for RenderState {}

impl RenderState {
    pub fn new() -> Result<Self, Error> {
        let mut handle: ffi::GhosttyRenderState = ptr::null_mut();
        // SAFETY: `state` is a valid render state slot; a NULL allocator
        // selects the library default.
        result(unsafe { ffi::ghostty_render_state_new(ptr::null(), &mut handle) })?;
        Ok(Self { handle })
    }

    /// Update from a terminal, consuming its dirty state.
    pub fn update(&mut self, terminal: &crate::Terminal) -> Result<(), Error> {
        // SAFETY: both handles are live.
        result(unsafe { ffi::ghostty_render_state_update(self.handle, terminal.handle) })
    }

    /// Mark all dirty render-state data as consumed. Call after a complete
    /// frame has been rendered.
    pub fn clean(&mut self) -> Result<(), Error> {
        // SAFETY: the handle is live.
        result(unsafe { ffi::ghostty_render_state_clean(self.handle) })
    }

    pub fn dirty(&self) -> Dirty {
        let mut v: ffi::GhosttyRenderStateDirty = 0;
        // SAFETY: `out` points to the enum output type.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_DIRTY,
                (&mut v as *mut i32).cast(),
            )
        })
        .ok();
        match v {
            ffi::GHOSTTY_RENDER_STATE_DIRTY_PARTIAL => Dirty::Partial,
            ffi::GHOSTTY_RENDER_STATE_DIRTY_FULL => Dirty::Full,
            _ => Dirty::False,
        }
    }

    /// The frame's colors: defaults, optional cursor color and the palette.
    pub fn colors(&self) -> Result<Colors, Error> {
        let mut raw: ffi::GhosttyRenderStateColors = unsafe { std::mem::zeroed() };
        raw.size = size_of::<ffi::GhosttyRenderStateColors>();
        // SAFETY: `out` points to a sized Colors struct with `size` set.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_COLORS,
                (&mut raw as *mut ffi::GhosttyRenderStateColors).cast(),
            )
        })?;
        Ok(Colors {
            background: raw.background.into(),
            foreground: raw.foreground.into(),
            cursor: raw.cursor_has_value.then(|| raw.cursor.into()),
            palette: raw.palette.iter().map(|c| (*c).into()).collect(),
        })
    }

    /// The cursor as seen in the viewport; `None` when it is scrolled out.
    pub fn cursor(&self) -> Result<Option<Cursor>, Error> {
        let mut raw: ffi::GhosttyRenderStateCursor = unsafe { std::mem::zeroed() };
        raw.size = size_of::<ffi::GhosttyRenderStateCursor>();
        // SAFETY: `out` points to a sized Cursor struct with `size` set.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_CURSOR,
                (&mut raw as *mut ffi::GhosttyRenderStateCursor).cast(),
            )
        })?;
        Ok(raw.viewport_has_value.then(|| Cursor {
            x: raw.viewport_x,
            y: raw.viewport_y,
            wide_tail: raw.wide_tail,
            visible: raw.visible,
            blinking: raw.blinking,
            password_input: raw.password_input,
            style: CursorStyle::from_raw(raw.visual_style),
        }))
    }

    /// Every row the last update captured, top to bottom.
    pub fn rows(&self) -> Result<Vec<Row>, Error> {
        let mut iter: ffi::GhosttyRenderStateRowIterator = ptr::null_mut();
        // SAFETY: `out_iterator` is a valid iterator slot.
        result(unsafe { ffi::ghostty_render_state_row_iterator_new(ptr::null(), &mut iter) })?;
        // SAFETY: the state handle is live.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                (&mut iter as *mut ffi::GhosttyRenderStateRowIterator).cast(),
            )
        })
        .inspect_err(|_| {
            // SAFETY: the iterator was created above.
            unsafe { ffi::ghostty_render_state_row_iterator_free(iter) };
        })?;

        let mut cells: ffi::GhosttyRenderStateRowCells = ptr::null_mut();
        // SAFETY: `out_cells` is a valid row cells slot; freed before return.
        let cells_result =
            result(unsafe { ffi::ghostty_render_state_row_cells_new(ptr::null(), &mut cells) });

        let mut out = Vec::new();
        if cells_result.is_ok() {
            // SAFETY: both the iterator and the cells handle are live.
            while ffi::ghostty_render_state_row_iterator_next(iter) {
                out.push(read_row(iter, &mut cells));
            }
        }
        // SAFETY: both handles are live exactly once here.
        unsafe {
            ffi::ghostty_render_state_row_cells_free(cells);
            ffi::ghostty_render_state_row_iterator_free(iter);
        }
        cells_result?;
        Ok(out)
    }

    /// Stream every row captured by the last update without per-cell `String` allocations.
    pub fn visit_rows(&self, mut visit: impl FnMut(RowMeta, &mut RowCellsIter)) -> Result<(), Error> {
        let mut iter: ffi::GhosttyRenderStateRowIterator = ptr::null_mut();
        // SAFETY: `out_iterator` is a valid iterator slot.
        result(unsafe { ffi::ghostty_render_state_row_iterator_new(ptr::null(), &mut iter) })?;
        // SAFETY: the state handle is live.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                (&mut iter as *mut ffi::GhosttyRenderStateRowIterator).cast(),
            )
        })
        .inspect_err(|_| {
            // SAFETY: the iterator was created above.
            unsafe { ffi::ghostty_render_state_row_iterator_free(iter) };
        })?;

        let mut cells: ffi::GhosttyRenderStateRowCells = ptr::null_mut();
        // SAFETY: `out_cells` is a valid row cells slot; freed before return.
        let cells_result =
            result(unsafe { ffi::ghostty_render_state_row_cells_new(ptr::null(), &mut cells) });

        if cells_result.is_ok() {
            // SAFETY: both the iterator and the cells handle are live.
            while ffi::ghostty_render_state_row_iterator_next(iter) {
                let mut id = RowId::default();
                // SAFETY: `out` points to a RowId.
                result(unsafe {
                    ffi::ghostty_render_state_row_get(
                        iter,
                        ffi::GHOSTTY_RENDER_STATE_ROW_DATA_ID,
                        (&mut id as *mut RowId).cast(),
                    )
                })
                .ok();
                // SAFETY: `out` receives the populated row cells handle.
                result(unsafe {
                    ffi::ghostty_render_state_row_get(
                        iter,
                        ffi::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                        (&mut cells as *mut ffi::GhosttyRenderStateRowCells).cast(),
                    )
                })
                .ok();
                let meta = RowMeta {
                    viewport_y: row_i32(iter, ffi::GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y),
                    id,
                    dirty: row_bool(iter, ffi::GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY),
                };
                let mut row_cells = RowCellsIter { raw: cells };
                visit(meta, &mut row_cells);
            }
        }
        // SAFETY: both handles are live exactly once here.
        unsafe {
            ffi::ghostty_render_state_row_cells_free(cells);
            ffi::ghostty_render_state_row_iterator_free(iter);
        }
        cells_result
    }

    /// Every image placement the last update captured, in storage order.
    /// Sort by layer, then by z, before drawing.
    pub fn images(&self) -> Result<Vec<ImagePlacement>, Error> {
        let mut iter: ffi::GhosttyRenderStateImageIterator = ptr::null_mut();
        // SAFETY: `out_iterator` is a valid iterator slot.
        result(unsafe { ffi::ghostty_render_state_image_iterator_new(ptr::null(), &mut iter) })?;
        // SAFETY: the state handle is live.
        result(unsafe {
            ffi::ghostty_render_state_get(
                self.handle,
                ffi::GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR,
                (&mut iter as *mut ffi::GhosttyRenderStateImageIterator).cast(),
            )
        })
        .inspect_err(|_| {
            // SAFETY: the iterator was created above.
            unsafe { ffi::ghostty_render_state_image_iterator_free(iter) };
        })?;

        let mut out = Vec::new();
        // SAFETY: the iterator is populated.
        while ffi::ghostty_render_state_image_iterator_next(iter) {
            let mut placement = ImagePlacement {
                protocol: ImageProtocol::Kitty,
                image_id: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_ID),
                image_generation: image_u64(
                    iter,
                    ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_GENERATION,
                ),
                layer: ImageLayer::AboveText,
                z: image_i32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_Z),
                viewport_col: image_i32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_COL),
                viewport_row: image_i32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_ROW),
                grid_cols: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_GRID_COLS),
                grid_rows: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_GRID_ROWS),
                cell_offset_x: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_X),
                cell_offset_y: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_Y),
                pixel_width: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_WIDTH),
                pixel_height: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_HEIGHT),
                source_x: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_X),
                source_y: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_Y),
                source_width: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_WIDTH),
                source_height: image_u32(iter, ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_HEIGHT),
                kitty_placement_id: image_u32(
                    iter,
                    ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_KITTY_PLACEMENT_ID,
                ),
                kitty_kind: KittyPlacementKind::Fixed,
            };
            let mut layer: ffi::GhosttyImageLayer = 0;
            // SAFETY: `out` points to the enum output type.
            if result(unsafe {
                ffi::ghostty_render_state_image_get(
                    iter,
                    ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_LAYER,
                    (&mut layer as *mut i32).cast(),
                )
            })
            .is_ok()
            {
                placement.layer = match layer {
                    ffi::GHOSTTY_IMAGE_LAYER_BELOW_BACKGROUND => ImageLayer::BelowBackground,
                    ffi::GHOSTTY_IMAGE_LAYER_BELOW_TEXT => ImageLayer::BelowText,
                    _ => ImageLayer::AboveText,
                };
            }
            let mut kind: ffi::GhosttyRenderStateKittyPlacementKind = 0;
            // SAFETY: `out` points to the enum output type.
            if result(unsafe {
                ffi::ghostty_render_state_image_get(
                    iter,
                    ffi::GHOSTTY_RENDER_STATE_IMAGE_DATA_KITTY_KIND,
                    (&mut kind as *mut i32).cast(),
                )
            })
            .is_ok()
            {
                placement.kitty_kind = match kind {
                    ffi::GHOSTTY_RENDER_STATE_KITTY_PLACEMENT_KIND_VIRTUAL => {
                        KittyPlacementKind::Virtual
                    }
                    ffi::GHOSTTY_RENDER_STATE_KITTY_PLACEMENT_KIND_RELATIVE => {
                        KittyPlacementKind::Relative
                    }
                    _ => KittyPlacementKind::Fixed,
                };
            }
            out.push(placement);
        }
        // SAFETY: the iterator is live exactly once here.
        unsafe { ffi::ghostty_render_state_image_iterator_free(iter) };
        Ok(out)
    }
}

impl Drop for RenderState {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_render_state_free(self.handle) };
    }
}

fn row_i32(iter: ffi::GhosttyRenderStateRowIterator, data: ffi::GhosttyRenderStateRowData) -> i32 {
    let mut v: i32 = 0;
    // SAFETY: `out` points to an i32, the documented output type.
    result(unsafe { ffi::ghostty_render_state_row_get(iter, data, (&mut v as *mut i32).cast()) })
        .ok();
    v
}

fn row_bool(
    iter: ffi::GhosttyRenderStateRowIterator,
    data: ffi::GhosttyRenderStateRowData,
) -> bool {
    let mut v: bool = false;
    // SAFETY: `out` points to a bool, the documented output type.
    result(unsafe { ffi::ghostty_render_state_row_get(iter, data, (&mut v as *mut bool).cast()) })
        .ok();
    v
}

fn read_row(
    iter: ffi::GhosttyRenderStateRowIterator,
    cells: &mut ffi::GhosttyRenderStateRowCells,
) -> Row {
    let selection = {
        let mut raw = ffi::GhosttyRenderStateRowSelection {
            size: 0,
            start_x: 0,
            end_x: 0,
        };
        raw.size = size_of::<ffi::GhosttyRenderStateRowSelection>();
        // SAFETY: `out` points to a sized RowSelection struct with `size` set.
        match unsafe {
            ffi::ghostty_render_state_row_get(
                iter,
                ffi::GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION,
                (&mut raw as *mut ffi::GhosttyRenderStateRowSelection).cast(),
            )
        } {
            ffi::GHOSTTY_SUCCESS => Some((raw.start_x, raw.end_x)),
            _ => None,
        }
    };

    let mut id = RowId::default();
    // SAFETY: `out` points to a RowId, the documented output type.
    result(unsafe {
        ffi::ghostty_render_state_row_get(
            iter,
            ffi::GHOSTTY_RENDER_STATE_ROW_DATA_ID,
            (&mut id as *mut RowId).cast(),
        )
    })
    .ok();

    // Populate the reusable cells handle with this row.
    // SAFETY: `out` receives a row cells handle that is live.
    result(unsafe {
        ffi::ghostty_render_state_row_get(
            iter,
            ffi::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
            (cells as *mut ffi::GhosttyRenderStateRowCells).cast(),
        )
    })
    .ok();

    let mut cell_list = Vec::new();
    // SAFETY: the cells handle is populated.
    while ffi::ghostty_render_state_row_cells_next(*cells) {
        cell_list.push(read_cell(*cells));
    }

    Row {
        viewport_y: row_i32(iter, ffi::GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y),
        id,
        dirty: row_bool(iter, ffi::GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY),
        selection,
        cells: cell_list,
    }
}

fn cells_u32(
    cells: ffi::GhosttyRenderStateRowCells,
    data: ffi::GhosttyRenderStateRowCellsData,
) -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `out` points to a u32, the documented output type.
    result(unsafe {
        ffi::ghostty_render_state_row_cells_get(cells, data, (&mut v as *mut u32).cast())
    })
    .ok();
    v
}

fn cells_color(
    cells: ffi::GhosttyRenderStateRowCells,
    data: ffi::GhosttyRenderStateRowCellsData,
) -> Option<Rgb> {
    let mut v = ffi::GhosttyColorRgb { r: 0, g: 0, b: 0 };
    // SAFETY: `out` points to a GhosttyColorRgb, the documented output type.
    (unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            data,
            (&mut v as *mut ffi::GhosttyColorRgb).cast(),
        )
    } == ffi::GHOSTTY_SUCCESS)
        .then(|| v.into())
}

fn read_cell(cells: ffi::GhosttyRenderStateRowCells) -> Cell {
    let text = cell_utf8(cells);
    let mut style = ffi::GhosttyStyle {
        fg_color: ffi::GhosttyStyleColor {
            tag: 0,
            value: unsafe { std::mem::zeroed() },
        },
        bg_color: ffi::GhosttyStyleColor {
            tag: 0,
            value: unsafe { std::mem::zeroed() },
        },
        underline_color: ffi::GhosttyStyleColor {
            tag: 0,
            value: unsafe { std::mem::zeroed() },
        },
        flags: 0,
        reserved: 0,
    };
    // SAFETY: `out` points to a GhosttyStyle, the documented output type.
    result(unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE,
            (&mut style as *mut ffi::GhosttyStyle).cast(),
        )
    })
    .ok();

    let mut wide: ffi::GhosttyCellWide = 0;
    let mut raw_cell: ffi::GhosttyCell = 0;
    // SAFETY: `out` points to a GhosttyCell (u64), the documented type.
    result(unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW,
            (&mut raw_cell as *mut u64).cast(),
        )
    })
    .ok();
    // SAFETY: `out` points to the enum output type.
    result(unsafe {
        ffi::ghostty_cell_get(
            raw_cell,
            ffi::GHOSTTY_CELL_DATA_WIDE,
            (&mut wide as *mut i32).cast(),
        )
    })
    .ok();

    Cell {
        graphemes: cells_u32(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_LEN,
        ),
        text,
        fg: cells_color(cells, ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR),
        bg: cells_color(cells, ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR),
        style: Style::from_raw(style),
        wide: Wide::from(wide),
        selected: cells_bool(cells, ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_SELECTED),
    }
}

fn cells_bool(
    cells: ffi::GhosttyRenderStateRowCells,
    data: ffi::GhosttyRenderStateRowCellsData,
) -> bool {
    let mut v: bool = false;
    // SAFETY: `out` points to a bool, the documented output type.
    result(unsafe {
        ffi::ghostty_render_state_row_cells_get(cells, data, (&mut v as *mut bool).cast())
    })
    .ok();
    v
}

fn cell_utf8(cells: ffi::GhosttyRenderStateRowCells) -> String {
    // Fast path: 99.99% of terminal cells (ASCII, CJK, emoji clusters) fit in 32 bytes
    // on the stack, avoiding the two-pass size query and intermediate Vec allocation.
    let mut stack = [0_u8; 32];
    let mut out = ffi::GhosttyBuffer {
        ptr: stack.as_mut_ptr(),
        cap: stack.len(),
        len: 0,
    };
    // SAFETY: `out` points to a stack buffer of 32 writable bytes.
    let mut code = unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
            (&mut out as *mut ffi::GhosttyBuffer).cast(),
        )
    };
    if code == ffi::GHOSTTY_SUCCESS {
        if out.len == 0 {
            return String::new();
        }
        let slice = stack.get(..out.len).unwrap_or(&[]);
        return match std::str::from_utf8(slice) {
            Ok(s) => s.to_owned(),
            Err(_) => String::from_utf8_lossy(slice).into_owned(),
        };
    }
    if code != ffi::GHOSTTY_OUT_OF_SPACE || out.len == 0 {
        return String::new();
    }
    let mut buf = vec![0_u8; out.len];
    let mut heap_out = ffi::GhosttyBuffer {
        ptr: buf.as_mut_ptr(),
        cap: buf.len(),
        len: 0,
    };
    // SAFETY: `heap_out` points to a GhosttyBuffer backed by an owned Vec.
    code = unsafe {
        ffi::ghostty_render_state_row_cells_get(
            cells,
            ffi::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
            (&mut heap_out as *mut ffi::GhosttyBuffer).cast(),
        )
    };
    if code != ffi::GHOSTTY_SUCCESS {
        return String::new();
    }
    buf.truncate(heap_out.len);
    String::from_utf8(buf)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn image_u32(
    iter: ffi::GhosttyRenderStateImageIterator,
    data: ffi::GhosttyRenderStateImageData,
) -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `out` points to a u32, the documented output type.
    result(unsafe { ffi::ghostty_render_state_image_get(iter, data, (&mut v as *mut u32).cast()) })
        .ok();
    v
}

fn image_u64(
    iter: ffi::GhosttyRenderStateImageIterator,
    data: ffi::GhosttyRenderStateImageData,
) -> u64 {
    let mut v: u64 = 0;
    // SAFETY: `out` points to a u64, the documented output type.
    result(unsafe { ffi::ghostty_render_state_image_get(iter, data, (&mut v as *mut u64).cast()) })
        .ok();
    v
}

fn image_i32(
    iter: ffi::GhosttyRenderStateImageIterator,
    data: ffi::GhosttyRenderStateImageData,
) -> i32 {
    let mut v: i32 = 0;
    // SAFETY: `out` points to an i32, the documented output type.
    result(unsafe { ffi::ghostty_render_state_image_get(iter, data, (&mut v as *mut i32).cast()) })
        .ok();
    v
}
