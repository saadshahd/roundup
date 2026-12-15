//! Safe, idiomatic Rust wrapper over libghostty-vt.
//!
//! [`Terminal`] is the entry point: write VT data in with
//! [`Terminal::vt_write`], read the screen incrementally with
//! [`RenderState`], and register the effects a running program asks for with
//! [`Terminal::set_effects`]. Find bar, selection and copy-out live in
//! [`Search`], [`Selection`] and [`Formatter`]; key, mouse and paste input
//! encode through [`KeyEncoder`], [`MouseEncoder`] and
//! [`Terminal::paste`].
//!
//! The underlying library is loaded at link time from the directory in
//! `GHOSTTY_VT_LIB_DIR` (see `crates/ghostty-vt-sys`). Test it with:
//!
//! ```sh
//! GHOSTTY_VT_LIB_DIR=…/zig-out/lib cargo test -p ghostty-vt
//! ```

#![allow(clippy::multiple_unsafe_ops_per_block)]

mod effects;
mod formatter;
mod grid_ref;
mod input;
mod kitty;
mod paste;
mod render;
mod search;
mod selection;
mod terminal;
mod types;

pub use effects::{
    ClipboardLocation, ClipboardRead, ClipboardWrite, ClipboardWriteResult, ColorScheme, Effects,
    ProgramStatus, ProgramStatusKind, ProgramStatusState, PromptKind, SemanticPromptEvent,
    SemanticPromptKind, Terminator, UnknownKind, UnknownSequence,
};
pub use formatter::{
    EXTRA_CHARSETS, EXTRA_CURSOR, EXTRA_HYPERLINK, EXTRA_KEYBOARD, EXTRA_KITTY_KEYBOARD,
    EXTRA_MODES, EXTRA_PALETTE, EXTRA_PROTECTION, EXTRA_PWD, EXTRA_SCROLLING_REGION, EXTRA_STYLE,
    EXTRA_TABSTOPS, EXTRAS_ALL, EXTRAS_NONE, Extras, Format, Formatter,
};
pub use ghostty_vt_sys::{
    GHOSTTY_KEY_A, GHOSTTY_KEY_C, GHOSTTY_KITTY_KEY_ALL, GHOSTTY_KITTY_KEY_DISABLED,
    GHOSTTY_KITTY_KEY_DISAMBIGUATE, GHOSTTY_KITTY_KEY_REPORT_ALL,
    GHOSTTY_KITTY_KEY_REPORT_ALTERNATES, GHOSTTY_KITTY_KEY_REPORT_ASSOCIATED,
    GHOSTTY_KITTY_KEY_REPORT_EVENTS, GHOSTTY_MODS_ALT, GHOSTTY_MODS_CAPS_LOCK, GHOSTTY_MODS_CTRL,
    GHOSTTY_MODS_NUM_LOCK, GHOSTTY_MODS_SHIFT, GHOSTTY_MODS_SUPER,
};
pub use grid_ref::{GridRefCell, TrackedGridRef};
pub use input::{
    Key, KeyAction, KeyEncoder, KeyEvent, KittyKeyFlags, Mods, MouseAction, MouseButton,
    MouseEncoder, MouseEvent, MouseFormat, TrackingMode,
};
pub use kitty::{ImageFormat, KittyGraphicsRef, KittyImage, KittyPlacement};
pub use paste::{Paste, PasteSource, encode as paste_encode, is_safe as paste_is_safe};
pub use render::{
    Cell, CellRef, Colors, Cursor, CursorStyle, Dirty, ImageLayer, ImagePlacement, ImageProtocol,
    KittyPlacementKind, RenderState, Row, RowCellsIter, RowId, RowMeta,
};
pub use search::{Search, Status};
pub use selection::Selection;
pub use terminal::{CursorPos, ScrollViewport, Scrollbar, Terminal};
pub use types::{
    Error, Mode, PointCoord, PointTag, Rgb, Screen, Style, StyleColor, UnderlineStyle, Wide,
};
