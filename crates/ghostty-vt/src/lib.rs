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

/// Re-exported physical key and modifier constants from `libghostty-vt`.
pub mod keys {
    pub use ghostty_vt_sys::{
        GHOSTTY_KEY_A, GHOSTTY_KEY_ARROW_DOWN, GHOSTTY_KEY_ARROW_LEFT, GHOSTTY_KEY_ARROW_RIGHT,
        GHOSTTY_KEY_ARROW_UP, GHOSTTY_KEY_B, GHOSTTY_KEY_BACKQUOTE, GHOSTTY_KEY_BACKSLASH,
        GHOSTTY_KEY_BACKSPACE, GHOSTTY_KEY_BRACKET_LEFT, GHOSTTY_KEY_BRACKET_RIGHT, GHOSTTY_KEY_C,
        GHOSTTY_KEY_COMMA, GHOSTTY_KEY_D, GHOSTTY_KEY_DELETE, GHOSTTY_KEY_DIGIT_0,
        GHOSTTY_KEY_DIGIT_1, GHOSTTY_KEY_DIGIT_2, GHOSTTY_KEY_DIGIT_3, GHOSTTY_KEY_DIGIT_4,
        GHOSTTY_KEY_DIGIT_5, GHOSTTY_KEY_DIGIT_6, GHOSTTY_KEY_DIGIT_7, GHOSTTY_KEY_DIGIT_8,
        GHOSTTY_KEY_DIGIT_9, GHOSTTY_KEY_E, GHOSTTY_KEY_END, GHOSTTY_KEY_ENTER, GHOSTTY_KEY_EQUAL,
        GHOSTTY_KEY_ESCAPE, GHOSTTY_KEY_F, GHOSTTY_KEY_F1, GHOSTTY_KEY_F2, GHOSTTY_KEY_F3,
        GHOSTTY_KEY_F4, GHOSTTY_KEY_F5, GHOSTTY_KEY_F6, GHOSTTY_KEY_F7, GHOSTTY_KEY_F8,
        GHOSTTY_KEY_F9, GHOSTTY_KEY_F10, GHOSTTY_KEY_F11, GHOSTTY_KEY_F12, GHOSTTY_KEY_F13,
        GHOSTTY_KEY_F14, GHOSTTY_KEY_F15, GHOSTTY_KEY_F16, GHOSTTY_KEY_F17, GHOSTTY_KEY_F18,
        GHOSTTY_KEY_F19, GHOSTTY_KEY_F20, GHOSTTY_KEY_G, GHOSTTY_KEY_H, GHOSTTY_KEY_HOME,
        GHOSTTY_KEY_I, GHOSTTY_KEY_INSERT, GHOSTTY_KEY_J, GHOSTTY_KEY_K, GHOSTTY_KEY_L,
        GHOSTTY_KEY_M, GHOSTTY_KEY_MINUS, GHOSTTY_KEY_N, GHOSTTY_KEY_NUMPAD_0,
        GHOSTTY_KEY_NUMPAD_1, GHOSTTY_KEY_NUMPAD_2, GHOSTTY_KEY_NUMPAD_3, GHOSTTY_KEY_NUMPAD_4,
        GHOSTTY_KEY_NUMPAD_5, GHOSTTY_KEY_NUMPAD_6, GHOSTTY_KEY_NUMPAD_7, GHOSTTY_KEY_NUMPAD_8,
        GHOSTTY_KEY_NUMPAD_9, GHOSTTY_KEY_NUMPAD_ADD, GHOSTTY_KEY_NUMPAD_CLEAR,
        GHOSTTY_KEY_NUMPAD_DECIMAL, GHOSTTY_KEY_NUMPAD_DIVIDE, GHOSTTY_KEY_NUMPAD_ENTER,
        GHOSTTY_KEY_NUMPAD_EQUAL, GHOSTTY_KEY_NUMPAD_MULTIPLY, GHOSTTY_KEY_NUMPAD_SUBTRACT,
        GHOSTTY_KEY_O, GHOSTTY_KEY_P, GHOSTTY_KEY_PAGE_DOWN, GHOSTTY_KEY_PAGE_UP,
        GHOSTTY_KEY_PERIOD, GHOSTTY_KEY_Q, GHOSTTY_KEY_QUOTE, GHOSTTY_KEY_R, GHOSTTY_KEY_S,
        GHOSTTY_KEY_SEMICOLON, GHOSTTY_KEY_SLASH, GHOSTTY_KEY_SPACE, GHOSTTY_KEY_T,
        GHOSTTY_KEY_TAB, GHOSTTY_KEY_U, GHOSTTY_KEY_UNIDENTIFIED, GHOSTTY_KEY_V, GHOSTTY_KEY_W,
        GHOSTTY_KEY_X, GHOSTTY_KEY_Y, GHOSTTY_KEY_Z, GHOSTTY_MODS_ALT, GHOSTTY_MODS_CAPS_LOCK,
        GHOSTTY_MODS_CTRL, GHOSTTY_MODS_SHIFT, GHOSTTY_MODS_SUPER,
    };
}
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
