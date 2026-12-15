//! Format terminal content as plain text, VT sequences, or HTML.

use std::marker::PhantomData;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::types::{Error, result};
use crate::{Selection, Terminal};

/// Terminal content output format.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// Plain text, no escape sequences.
    Plain,
    /// VT sequences preserving colors, styles, URLs.
    Vt,
    /// HTML with inline styles.
    Html,
}

/// Terminal state to add to VT output, as a bitmask.
pub type Extras = u32;

pub const EXTRA_PALETTE: Extras = 1 << 0;
pub const EXTRA_MODES: Extras = 1 << 1;
pub const EXTRA_SCROLLING_REGION: Extras = 1 << 2;
pub const EXTRA_TABSTOPS: Extras = 1 << 3;
pub const EXTRA_PWD: Extras = 1 << 4;
pub const EXTRA_KEYBOARD: Extras = 1 << 5;
pub const EXTRA_CURSOR: Extras = 1 << 6;
pub const EXTRA_STYLE: Extras = 1 << 7;
pub const EXTRA_HYPERLINK: Extras = 1 << 8;
pub const EXTRA_PROTECTION: Extras = 1 << 9;
pub const EXTRA_KITTY_KEYBOARD: Extras = 1 << 10;
pub const EXTRA_CHARSETS: Extras = 1 << 11;
pub const EXTRAS_NONE: Extras = 0;
pub const EXTRAS_ALL: Extras = 0xFFF;

/// A view of a terminal that can be turned into text as many times as you
/// like. Each format call reflects the terminal at that moment.
pub struct Formatter<'t> {
    raw: ffi::GhosttyFormatter,
    _t: PhantomData<&'t mut Terminal>,
}

// SAFETY: the C formatter owns its own state; moving is safe.
unsafe impl Send for Formatter<'_> {}

impl<'t> Formatter<'t> {
    /// Create a formatter for the terminal's active screen.
    pub fn new(terminal: &'t mut Terminal) -> Result<Self, Error> {
        let mut raw: ffi::GhosttyFormatter = ptr::null_mut();
        // SAFETY: `out` is a valid formatter slot and the terminal a live
        // handle.
        result(unsafe {
            ffi::ghostty_formatter_terminal_new(ptr::null(), &mut raw, terminal.handle)
        })?;
        Ok(Self {
            raw,
            _t: PhantomData,
        })
    }

    /// Set the output format.
    pub fn set_format(&mut self, format: Format) -> Result<(), Error> {
        let raw = match format {
            Format::Plain => ffi::GHOSTTY_FORMATTER_FORMAT_PLAIN,
            Format::Vt => ffi::GHOSTTY_FORMATTER_FORMAT_VT,
            Format::Html => ffi::GHOSTTY_FORMATTER_FORMAT_HTML,
        };
        self.set(ffi::GHOSTTY_FORMATTER_OPT_EMIT, (&raw as *const i32).cast())
    }

    /// Join lines that wrapped because they were too long for the screen.
    pub fn set_unwrap(&mut self, unwrap: bool) -> Result<(), Error> {
        self.set(
            ffi::GHOSTTY_FORMATTER_OPT_UNWRAP,
            (&unwrap as *const bool).cast(),
        )
    }

    /// Remove spaces from the end of each line that has other text.
    pub fn set_trim(&mut self, trim: bool) -> Result<(), Error> {
        self.set(
            ffi::GHOSTTY_FORMATTER_OPT_TRIM,
            (&trim as *const bool).cast(),
        )
    }

    /// Terminal state to add to VT output.
    pub fn set_extras(&mut self, extras: Extras) -> Result<(), Error> {
        self.set(
            ffi::GHOSTTY_FORMATTER_OPT_EXTRAS,
            (&extras as *const Extras).cast(),
        )
    }

    /// Format only the content inside a selection; `None` formats the whole
    /// screen again.
    pub fn set_selection(&mut self, selection: Option<&Selection>) -> Result<(), Error> {
        let value = match selection {
            Some(s) => (&s.raw as *const ffi::GhosttySelection).cast(),
            None => ptr::null(),
        };
        self.set(ffi::GHOSTTY_FORMATTER_OPT_SELECTION, value)
    }

    fn set(
        &mut self,
        option: ffi::GhosttyFormatterOption,
        value: *const std::ffi::c_void,
    ) -> Result<(), Error> {
        // SAFETY: each value pointer matches the option's documented type.
        result(unsafe { ffi::ghostty_formatter_set(self.raw, option, value) })
    }

    /// Run the formatter and return the output.
    pub fn format(&mut self) -> Result<Vec<u8>, Error> {
        let mut needed: usize = 0;
        // Size query: OUT_OF_SPACE carries the required size, SUCCESS with
        // zero means empty output.
        // SAFETY: a NULL buffer with length zero is a documented size query.
        let mut code =
            unsafe { ffi::ghostty_formatter_format_buf(self.raw, ptr::null_mut(), 0, &mut needed) };
        if code == ffi::GHOSTTY_OUT_OF_SPACE {
            let mut buf = vec![0_u8; needed];
            let mut written: usize = 0;
            // SAFETY: `buf` is an owned, mutable buffer.
            code = unsafe {
                ffi::ghostty_formatter_format_buf(
                    self.raw,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut written,
                )
            };
            result(code)?;
            buf.truncate(written);
            return Ok(buf);
        }
        result(code)?;
        Ok(Vec::new())
    }
}

impl Drop for Formatter<'_> {
    fn drop(&mut self) {
        // SAFETY: the handle is live exactly once here.
        unsafe { ffi::ghostty_formatter_free(self.raw) };
    }
}
