//! Selections: ranges of terminal content between two cells.

use ghostty_vt_sys as ffi;

/// A range of terminal content between two cells.
///
/// A snapshot: valid only until the next change to the terminal. Derive one
/// with [`crate::Terminal::select_word`] and friends, and install it with
/// [`crate::Terminal::set_selection`].
#[derive(Clone, Copy)]
pub struct Selection {
    pub(crate) raw: ffi::GhosttySelection,
}

impl Selection {
    /// Whether this is a rectangular block rather than a linear selection.
    pub fn rectangle(&self) -> bool {
        self.raw.rectangle
    }
}
