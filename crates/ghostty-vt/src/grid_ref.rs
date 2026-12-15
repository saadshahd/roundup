//! Grid references: snapshots and tracked references.

use std::ptr;

use ghostty_vt_sys as ffi;

use crate::Terminal;
use crate::types::{Error, PointCoord, PointTag, Wide, result};

/// A single cell read through a grid reference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GridRefCell {
    /// The cell's primary codepoint, 0 when the cell has no text.
    pub codepoint: u32,
    pub has_text: bool,
    pub wide: Wide,
}

pub(crate) fn read_grid_ref_cell(raw: &ffi::GhosttyGridRef) -> GridRefCell {
    let mut cell: ffi::GhosttyCell = 0;
    // SAFETY: `ref_` is a valid snapshot reference and `out_cell` a valid
    // cell slot.
    if result(unsafe { ffi::ghostty_grid_ref_cell(raw, &mut cell) }).is_err() {
        return GridRefCell {
            codepoint: 0,
            has_text: false,
            wide: Wide::Narrow,
        };
    }
    GridRefCell {
        codepoint: cell_get_u32(cell, ffi::GHOSTTY_CELL_DATA_CODEPOINT),
        has_text: cell_get_bool(cell, ffi::GHOSTTY_CELL_DATA_HAS_TEXT),
        wide: cell_get_wide(cell),
    }
}

fn cell_get_u32(cell: ffi::GhosttyCell, data: ffi::GhosttyCellData) -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `out` points to a u32, the documented output type.
    result(unsafe { ffi::ghostty_cell_get(cell, data, (&mut v as *mut u32).cast()) }).ok();
    v
}

fn cell_get_bool(cell: ffi::GhosttyCell, data: ffi::GhosttyCellData) -> bool {
    let mut v: bool = false;
    // SAFETY: `out` points to a bool, the documented output type.
    result(unsafe { ffi::ghostty_cell_get(cell, data, (&mut v as *mut bool).cast()) }).ok();
    v
}

fn cell_get_wide(cell: ffi::GhosttyCell) -> Wide {
    let mut v: ffi::GhosttyCellWide = 0;
    // SAFETY: `out` points to the enum output type.
    result(unsafe {
        ffi::ghostty_cell_get(
            cell,
            ffi::GHOSTTY_CELL_DATA_WIDE,
            (&mut v as *mut i32).cast(),
        )
    })
    .ok();
    Wide::from(v)
}

/// An owned grid reference that follows its cell across scrolling, pruning,
/// reflow and other page-list changes.
///
/// Outlives its terminal: once the terminal is freed the reference reports no
/// value and can still be freed.
pub struct TrackedGridRef {
    pub(crate) raw: ffi::GhosttyTrackedGridRef,
}

// SAFETY: the C handle owns its own state; no interior Rust data.
unsafe impl Send for TrackedGridRef {}

impl TrackedGridRef {
    /// Whether the reference currently points at meaningful content.
    pub fn has_value(&self) -> bool {
        // SAFETY: the handle is live (or freed, which the call reports).
        ffi::ghostty_tracked_grid_ref_has_value(self.raw)
    }

    /// The cell's current position in the requested coordinate system.
    pub fn point(&self, tag: PointTag) -> Option<PointCoord> {
        let mut raw = ffi::GhosttyPointCoordinate { x: 0, y: 0 };
        // SAFETY: `out_point` is a valid coordinate slot.
        match unsafe { ffi::ghostty_tracked_grid_ref_point(self.raw, tag.raw(), &mut raw) } {
            ffi::GHOSTTY_SUCCESS => Some(PointCoord { x: raw.x, y: raw.y }),
            _ => None,
        }
    }

    /// The cell the reference currently points at.
    pub fn cell(&self) -> Option<GridRefCell> {
        let mut raw = ffi::GhosttyGridRef {
            node: ptr::null_mut(),
            x: 0,
            y: 0,
        };
        // SAFETY: `out_ref` is a valid snapshot slot.
        match unsafe { ffi::ghostty_tracked_grid_ref_snapshot(self.raw, &mut raw) } {
            ffi::GHOSTTY_SUCCESS => Some(read_grid_ref_cell(&raw)),
            _ => None,
        }
    }

    /// Move the reference to a new point on the terminal.
    pub fn set(
        &mut self,
        terminal: &Terminal,
        tag: PointTag,
        coord: PointCoord,
    ) -> Result<(), Error> {
        terminal.tracked_grid_ref_set(self.raw, tag, coord)
    }
}

impl Drop for TrackedGridRef {
    fn drop(&mut self) {
        // SAFETY: the handle is freed exactly once; NULL is allowed.
        unsafe { ffi::ghostty_tracked_grid_ref_free(self.raw) };
    }
}
