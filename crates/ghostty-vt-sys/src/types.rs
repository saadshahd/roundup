//! Core value types: results, opaque handles, strings and buffers,
//! the allocator and io interfaces, colors, modes, cursor style and
//! mouse pointer shapes.

use std::ffi::c_void;

// --- types.h ---

/// Result codes. `GHOSTTY_SUCCESS` is zero, every error is negative.
pub type GhosttyResult = i32;

pub const GHOSTTY_SUCCESS: GhosttyResult = 0;
pub const GHOSTTY_OUT_OF_MEMORY: GhosttyResult = -1;
pub const GHOSTTY_INVALID_VALUE: GhosttyResult = -2;
pub const GHOSTTY_OUT_OF_SPACE: GhosttyResult = -3;
pub const GHOSTTY_NO_VALUE: GhosttyResult = -4;
pub const GHOSTTY_IO_ERROR: GhosttyResult = -5;
pub const GHOSTTY_LIMIT_EXCEEDED: GhosttyResult = -6;
pub const GHOSTTY_REJECTED: GhosttyResult = -7;
pub const GHOSTTY_UNSUPPORTED: GhosttyResult = -8;

// Opaque handles.
pub enum GhosttyTerminalImpl {}
pub type GhosttyTerminal = *mut GhosttyTerminalImpl;

pub enum GhosttyRenderStateImpl {}
pub type GhosttyRenderState = *mut GhosttyRenderStateImpl;

pub enum GhosttyRenderStateRowIteratorImpl {}
pub type GhosttyRenderStateRowIterator = *mut GhosttyRenderStateRowIteratorImpl;

pub enum GhosttyRenderStateRowCellsImpl {}
pub type GhosttyRenderStateRowCells = *mut GhosttyRenderStateRowCellsImpl;

pub enum GhosttyRenderStateImageIteratorImpl {}
pub type GhosttyRenderStateImageIterator = *mut GhosttyRenderStateImageIteratorImpl;

pub enum GhosttyTrackedGridRefImpl {}
pub type GhosttyTrackedGridRef = *mut GhosttyTrackedGridRefImpl;

pub enum GhosttyKittyGraphicsImpl {}
pub type GhosttyKittyGraphics = *mut GhosttyKittyGraphicsImpl;

pub enum GhosttyKittyGraphicsImageImpl {}
pub type GhosttyKittyGraphicsImage = *const GhosttyKittyGraphicsImageImpl;

pub enum GhosttyKittyGraphicsPlacementIteratorImpl {}
pub type GhosttyKittyGraphicsPlacementIterator = *mut GhosttyKittyGraphicsPlacementIteratorImpl;

pub enum GhosttySearchImpl {}
pub type GhosttySearch = *mut GhosttySearchImpl;

pub enum GhosttyFormatterImpl {}
pub type GhosttyFormatter = *mut GhosttyFormatterImpl;

pub enum GhosttyKeyEventImpl {}
pub type GhosttyKeyEvent = *mut GhosttyKeyEventImpl;

pub enum GhosttyKeyEncoderImpl {}
pub type GhosttyKeyEncoder = *mut GhosttyKeyEncoderImpl;

pub enum GhosttyMouseEventImpl {}
pub type GhosttyMouseEvent = *mut GhosttyMouseEventImpl;

pub enum GhosttyMouseEncoderImpl {}
pub type GhosttyMouseEncoder = *mut GhosttyMouseEncoderImpl;

/// A borrowed byte string (pointer + length).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyString {
    pub ptr: *const u8,
    pub len: usize,
}

/// A caller-provided byte buffer.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyBuffer {
    pub ptr: *mut u8,
    pub cap: usize,
    pub len: usize,
}

/// A buffer the library fills with Unicode codepoints.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyCodepointBuffer {
    pub ptr: *mut u32,
    pub cap: usize,
    pub len: usize,
}

// --- allocator.h ---

pub type GhosttyAllocatorAllocFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    len: usize,
    alignment: u8,
    ret_addr: usize,
) -> *mut c_void;
pub type GhosttyAllocatorResizeFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    memory: *mut c_void,
    memory_len: usize,
    alignment: u8,
    new_len: usize,
    ret_addr: usize,
) -> bool;
pub type GhosttyAllocatorRemapFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    memory: *mut c_void,
    memory_len: usize,
    alignment: u8,
    new_len: usize,
    ret_addr: usize,
) -> *mut c_void;
pub type GhosttyAllocatorFreeFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    memory: *mut c_void,
    memory_len: usize,
    alignment: u8,
    ret_addr: usize,
);

#[repr(C)]
pub struct GhosttyAllocatorVtable {
    pub alloc: GhosttyAllocatorAllocFn,
    pub resize: Option<GhosttyAllocatorResizeFn>,
    pub remap: Option<GhosttyAllocatorRemapFn>,
    pub free: GhosttyAllocatorFreeFn,
    pub reserved: [*mut c_void; 4],
}

#[repr(C)]
pub struct GhosttyAllocator {
    pub ctx: *mut c_void,
    pub vtable: *const GhosttyAllocatorVtable,
}

// --- io.h ---

pub type GhosttyWriterFn =
    unsafe extern "C" fn(userdata: *mut c_void, data: *const u8, len: usize) -> bool;

#[repr(C)]
pub struct GhosttyWriter {
    pub write: GhosttyWriterFn,
    pub userdata: *mut c_void,
}

pub type GhosttyMimeReaderFn =
    unsafe extern "C" fn(userdata: *mut c_void, mime: GhosttyString, writer: GhosttyWriter) -> bool;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyMimeReader {
    pub read: GhosttyMimeReaderFn,
    pub userdata: *mut c_void,
}

// --- color.h ---

/// RGB color value.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GhosttyColorRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

pub type GhosttyColorPaletteIndex = u8;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttyColorPaletteMask {
    pub bits: [u64; 4],
}

// --- device.h ---

pub type GhosttyColorScheme = i32;

pub const GHOSTTY_COLOR_SCHEME_LIGHT: GhosttyColorScheme = 0;
pub const GHOSTTY_COLOR_SCHEME_DARK: GhosttyColorScheme = 1;

// --- modes.h ---

pub type GhosttyMode = u16;

pub const fn ghostty_mode_new(value: u16, ansi: bool) -> GhosttyMode {
    (value & 0x7FFF) | ((ansi as u16) << 15)
}

pub const fn ghostty_mode_value(mode: GhosttyMode) -> u16 {
    mode & 0x7FFF
}

pub const fn ghostty_mode_ansi(mode: GhosttyMode) -> bool {
    (mode >> 15) != 0
}

pub type GhosttyModeReportState = i32;
pub const GHOSTTY_MODE_REPORT_NOT_RECOGNIZED: GhosttyModeReportState = 0;
pub const GHOSTTY_MODE_REPORT_SET: GhosttyModeReportState = 1;
pub const GHOSTTY_MODE_REPORT_RESET: GhosttyModeReportState = 2;
pub const GHOSTTY_MODE_REPORT_PERMANENTLY_SET: GhosttyModeReportState = 3;
pub const GHOSTTY_MODE_REPORT_PERMANENTLY_RESET: GhosttyModeReportState = 4;

// --- size_report.h ---

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GhosttySizeReportSize {
    pub rows: u16,
    pub columns: u16,
    pub cell_width: u32,
    pub cell_height: u32,
}

// --- cursor style (types.h) ---

pub type GhosttyCursorStyle = i32;
pub const GHOSTTY_CURSOR_STYLE_BAR: GhosttyCursorStyle = 0;
pub const GHOSTTY_CURSOR_STYLE_BLOCK: GhosttyCursorStyle = 1;
pub const GHOSTTY_CURSOR_STYLE_UNDERLINE: GhosttyCursorStyle = 2;
pub const GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW: GhosttyCursorStyle = 3;

// --- mouse.h ---

pub type GhosttyMouseShape = i32;
pub const GHOSTTY_MOUSE_SHAPE_DEFAULT: GhosttyMouseShape = 0;
pub const GHOSTTY_MOUSE_SHAPE_TEXT: GhosttyMouseShape = 8;

// ===========================================================================
// Functions
// ===========================================================================

unsafe extern "C" {
    // allocator.h
    pub safe fn ghostty_sized_init(ptr: *mut c_void, size: usize);
    pub fn ghostty_alloc(allocator: *const GhosttyAllocator, len: usize) -> *mut u8;
    pub fn ghostty_free(allocator: *const GhosttyAllocator, ptr: *mut u8, len: usize);
    // modes.h
    pub fn ghostty_mode_report_encode(
        mode: GhosttyMode,
        state: GhosttyModeReportState,
        buf: *mut u8,
        buf_len: usize,
        out_written: *mut usize,
    ) -> GhosttyResult;
}
