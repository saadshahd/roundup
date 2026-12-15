//! Paste request types and functions.

// --- paste.h ---

pub type GhosttyPasteSource = i32;
pub const GHOSTTY_PASTE_SOURCE_CLIPBOARD: GhosttyPasteSource = 0;
pub const GHOSTTY_PASTE_SOURCE_TEXT: GhosttyPasteSource = 1;

/// A paste request for `ghostty_terminal_paste`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyPaste {
    pub size: usize,
    pub location: GhosttyClipboardLocation,
    pub source: GhosttyPasteSource,
    pub mimes: *const GhosttyString,
    pub mimes_len: usize,
    pub reader: GhosttyMimeReader,
    pub allow_unsafe: bool,
}

// paste.h
use crate::terminal::*;
use crate::types::GhosttyMimeReader;
use crate::types::*;

unsafe extern "C" {
    pub fn ghostty_terminal_paste(
        terminal: GhosttyTerminal,
        paste: *const GhosttyPaste,
        out_pasted: *mut bool,
    ) -> GhosttyResult;
    pub safe fn ghostty_paste_is_safe(data: *const std::ffi::c_char, len: usize) -> bool;
    pub fn ghostty_paste_encode(
        data: *mut std::ffi::c_char,
        data_len: usize,
        bracketed: bool,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
}
