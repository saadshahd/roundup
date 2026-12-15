//! Common value types for the safe wrapper.

use ghostty_vt_sys as ffi;

/// An RGB color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

impl From<ffi::GhosttyColorRgb> for Rgb {
    fn from(c: ffi::GhosttyColorRgb) -> Self {
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
        }
    }
}

/// A color a style carries: unset, a palette index, or a direct RGB value.
///
/// `None` (unset) means the style does not choose a color and the terminal's
/// default for that slot should be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StyleColor {
    Palette(u8),
    Rgb(Rgb),
}

impl StyleColor {
    /// SAFETY: reads the union arm selected by `tag`.
    pub(crate) unsafe fn from_raw(raw: ffi::GhosttyStyleColor) -> Option<Self> {
        match raw.tag {
            ffi::GHOSTTY_STYLE_COLOR_PALETTE => Some(Self::Palette(unsafe { raw.value.palette })),
            ffi::GHOSTTY_STYLE_COLOR_RGB => Some(Self::Rgb(unsafe { raw.value.rgb }.into())),
            _ => None,
        }
    }
}

/// The complete visual style of a cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub blink: bool,
    pub inverse: bool,
    pub invisible: bool,
    pub strikethrough: bool,
    pub overline: bool,
    /// Underline style: none unless a value from [`UnderlineStyle`].
    pub underline: UnderlineStyle,
    pub fg: Option<StyleColor>,
    pub bg: Option<StyleColor>,
    pub underline_color: Option<StyleColor>,
}

/// Underline decoration of a cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum UnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

impl From<i32> for UnderlineStyle {
    fn from(v: i32) -> Self {
        match v {
            ffi::GHOSTTY_SGR_UNDERLINE_SINGLE => Self::Single,
            ffi::GHOSTTY_SGR_UNDERLINE_DOUBLE => Self::Double,
            ffi::GHOSTTY_SGR_UNDERLINE_CURLY => Self::Curly,
            ffi::GHOSTTY_SGR_UNDERLINE_DOTTED => Self::Dotted,
            ffi::GHOSTTY_SGR_UNDERLINE_DASHED => Self::Dashed,
            _ => Self::None,
        }
    }
}

impl Style {
    pub(crate) fn from_raw(raw: ffi::GhosttyStyle) -> Self {
        let flags = raw.flags;
        let underline =
            (flags & ffi::GHOSTTY_STYLE_UNDERLINE_MASK) >> ffi::GHOSTTY_STYLE_UNDERLINE_SHIFT;
        // SAFETY: the tag selects the union arm; documented in style.h.
        Self {
            bold: flags & ffi::GHOSTTY_STYLE_FLAG_BOLD != 0,
            italic: flags & ffi::GHOSTTY_STYLE_FLAG_ITALIC != 0,
            faint: flags & ffi::GHOSTTY_STYLE_FLAG_FAINT != 0,
            blink: flags & ffi::GHOSTTY_STYLE_FLAG_BLINK != 0,
            inverse: flags & ffi::GHOSTTY_STYLE_FLAG_INVERSE != 0,
            invisible: flags & ffi::GHOSTTY_STYLE_FLAG_INVISIBLE != 0,
            strikethrough: flags & ffi::GHOSTTY_STYLE_FLAG_STRIKETHROUGH != 0,
            overline: flags & ffi::GHOSTTY_STYLE_FLAG_OVERLINE != 0,
            underline: UnderlineStyle::from(underline as i32),
            // SAFETY: the tag selects the union arm; documented in style.h.
            fg: unsafe { StyleColor::from_raw(raw.fg_color) },
            // SAFETY: the tag selects the union arm; documented in style.h.
            bg: unsafe { StyleColor::from_raw(raw.bg_color) },
            // SAFETY: the tag selects the union arm; documented in style.h.
            underline_color: unsafe { StyleColor::from_raw(raw.underline_color) },
        }
    }
}

/// Width behavior of a cell.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wide {
    Narrow,
    Wide,
    /// Spacer after a wide character; do not render.
    SpacerTail,
    /// Spacer at the end of a soft-wrapped line.
    SpacerHead,
}

impl From<i32> for Wide {
    fn from(v: i32) -> Self {
        match v {
            ffi::GHOSTTY_CELL_WIDE_WIDE => Self::Wide,
            ffi::GHOSTTY_CELL_WIDE_SPACER_TAIL => Self::SpacerTail,
            ffi::GHOSTTY_CELL_WIDE_SPACER_HEAD => Self::SpacerHead,
            _ => Self::Narrow,
        }
    }
}

/// The active screen buffer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Primary,
    Alternate,
}

/// A coordinate in the terminal grid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PointCoord {
    pub x: u16,
    pub y: u32,
}

/// The coordinate system a [`PointCoord`] names a position in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PointTag {
    /// Active area where the cursor can move.
    Active,
    /// Visible viewport (changes when scrolled).
    Viewport,
    /// Full screen including scrollback.
    Screen,
    /// Scrollback history only.
    History,
}

impl PointTag {
    pub(crate) const fn raw(self) -> ffi::GhosttyPointTag {
        match self {
            Self::Active => ffi::GHOSTTY_POINT_TAG_ACTIVE,
            Self::Viewport => ffi::GHOSTTY_POINT_TAG_VIEWPORT,
            Self::Screen => ffi::GHOSTTY_POINT_TAG_SCREEN,
            Self::History => ffi::GHOSTTY_POINT_TAG_HISTORY,
        }
    }
}

/// Terminal mode, either an ANSI mode or a DEC private mode.
///
/// The number alone is not enough: ANSI mode 4 is insert mode while DEC
/// private mode 4 is slow scroll.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    DisableKeyboard,
    Insert,
    SendReceive,
    Linefeed,
    CursorKeys,
    Column132,
    SlowScroll,
    ReverseColors,
    Origin,
    Wraparound,
    Autorepeat,
    MouseEventX10,
    CursorBlinking,
    CursorVisible,
    EnableMode3,
    ReverseWrap,
    AltScreenLegacy,
    KeypadKeys,
    BackarrowKeyMode,
    LeftRightMargin,
    MouseEventNormal,
    MouseEventButton,
    MouseEventAny,
    FocusEvent,
    MouseFormatUtf8,
    MouseFormatSgr,
    MouseAlternateScroll,
    MouseFormatUrxvt,
    MouseFormatSgrPixels,
    IgnoreKeypadWithNumlock,
    AltEscPrefix,
    AltSendsEscape,
    ReverseWrapExtended,
    AltScreen,
    SaveCursor,
    AltScreenSaveCursorClearEnter,
    BracketedPaste,
    SynchronizedOutput,
    GraphemeCluster,
    ReportColorScheme,
    ReportVisibility,
    InBandSizeReports,
    KittyPasteEvents,
    Win32Input,
}

impl Mode {
    pub(crate) const fn packed(self) -> ffi::GhosttyMode {
        use Mode::*;
        match self {
            DisableKeyboard => ffi::ghostty_mode_new(2, true),
            Insert => ffi::ghostty_mode_new(4, true),
            SendReceive => ffi::ghostty_mode_new(12, true),
            Linefeed => ffi::ghostty_mode_new(20, true),
            CursorKeys => ffi::ghostty_mode_new(1, false),
            Column132 => ffi::ghostty_mode_new(3, false),
            SlowScroll => ffi::ghostty_mode_new(4, false),
            ReverseColors => ffi::ghostty_mode_new(5, false),
            Origin => ffi::ghostty_mode_new(6, false),
            Wraparound => ffi::ghostty_mode_new(7, false),
            Autorepeat => ffi::ghostty_mode_new(8, false),
            MouseEventX10 => ffi::ghostty_mode_new(9, false),
            CursorBlinking => ffi::ghostty_mode_new(12, false),
            CursorVisible => ffi::ghostty_mode_new(25, false),
            EnableMode3 => ffi::ghostty_mode_new(40, false),
            ReverseWrap => ffi::ghostty_mode_new(45, false),
            AltScreenLegacy => ffi::ghostty_mode_new(47, false),
            KeypadKeys => ffi::ghostty_mode_new(66, false),
            BackarrowKeyMode => ffi::ghostty_mode_new(67, false),
            LeftRightMargin => ffi::ghostty_mode_new(69, false),
            MouseEventNormal => ffi::ghostty_mode_new(1000, false),
            MouseEventButton => ffi::ghostty_mode_new(1002, false),
            MouseEventAny => ffi::ghostty_mode_new(1003, false),
            FocusEvent => ffi::ghostty_mode_new(1004, false),
            MouseFormatUtf8 => ffi::ghostty_mode_new(1005, false),
            MouseFormatSgr => ffi::ghostty_mode_new(1006, false),
            MouseAlternateScroll => ffi::ghostty_mode_new(1007, false),
            MouseFormatUrxvt => ffi::ghostty_mode_new(1015, false),
            MouseFormatSgrPixels => ffi::ghostty_mode_new(1016, false),
            IgnoreKeypadWithNumlock => ffi::ghostty_mode_new(1035, false),
            AltEscPrefix => ffi::ghostty_mode_new(1036, false),
            AltSendsEscape => ffi::ghostty_mode_new(1039, false),
            ReverseWrapExtended => ffi::ghostty_mode_new(1045, false),
            AltScreen => ffi::ghostty_mode_new(1047, false),
            SaveCursor => ffi::ghostty_mode_new(1048, false),
            AltScreenSaveCursorClearEnter => ffi::ghostty_mode_new(1049, false),
            BracketedPaste => ffi::ghostty_mode_new(2004, false),
            SynchronizedOutput => ffi::ghostty_mode_new(2026, false),
            GraphemeCluster => ffi::ghostty_mode_new(2027, false),
            ReportColorScheme => ffi::ghostty_mode_new(2031, false),
            ReportVisibility => ffi::ghostty_mode_new(2033, false),
            InBandSizeReports => ffi::ghostty_mode_new(2048, false),
            KittyPasteEvents => ffi::ghostty_mode_new(5522, false),
            Win32Input => ffi::ghostty_mode_new(9001, false),
        }
    }
}

/// Error returned by fallible wrapper calls, mirroring `GhosttyResult`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[non_exhaustive]
pub enum Error {
    InvalidValue,
    OutOfSpace,
    NoValue,
    IoError,
    LimitExceeded,
    Rejected,
    Unsupported,
    OutOfMemory,
    /// A result code this wrapper version does not know.
    Other(i32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidValue => write!(f, "invalid value"),
            Self::OutOfSpace => write!(f, "buffer too small"),
            Self::NoValue => write!(f, "no value"),
            Self::IoError => write!(f, "io error"),
            Self::LimitExceeded => write!(f, "limit exceeded"),
            Self::Rejected => write!(f, "rejected"),
            Self::Unsupported => write!(f, "unsupported"),
            Self::OutOfMemory => write!(f, "out of memory"),
            Self::Other(code) => write!(f, "unknown error {code}"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn result(code: ffi::GhosttyResult) -> Result<(), Error> {
    match code {
        ffi::GHOSTTY_SUCCESS => Ok(()),
        ffi::GHOSTTY_OUT_OF_MEMORY => Err(Error::OutOfMemory),
        ffi::GHOSTTY_INVALID_VALUE => Err(Error::InvalidValue),
        ffi::GHOSTTY_OUT_OF_SPACE => Err(Error::OutOfSpace),
        ffi::GHOSTTY_NO_VALUE => Err(Error::NoValue),
        ffi::GHOSTTY_IO_ERROR => Err(Error::IoError),
        ffi::GHOSTTY_LIMIT_EXCEEDED => Err(Error::LimitExceeded),
        ffi::GHOSTTY_REJECTED => Err(Error::Rejected),
        ffi::GHOSTTY_UNSUPPORTED => Err(Error::Unsupported),
        other => Err(Error::Other(other)),
    }
}

/// Map a result code that is not a plain success/failure (callers that use
/// `NO_VALUE` as a signal) into an `Error`. Callers pass a code they know is
/// not `GHOSTTY_SUCCESS`.
pub(crate) fn error(code: ffi::GhosttyResult) -> Error {
    match code {
        ffi::GHOSTTY_OUT_OF_MEMORY => Error::OutOfMemory,
        ffi::GHOSTTY_INVALID_VALUE => Error::InvalidValue,
        ffi::GHOSTTY_OUT_OF_SPACE => Error::OutOfSpace,
        ffi::GHOSTTY_NO_VALUE => Error::NoValue,
        ffi::GHOSTTY_IO_ERROR => Error::IoError,
        ffi::GHOSTTY_LIMIT_EXCEEDED => Error::LimitExceeded,
        ffi::GHOSTTY_REJECTED => Error::Rejected,
        ffi::GHOSTTY_UNSUPPORTED => Error::Unsupported,
        other => Error::Other(other),
    }
}

/// Converts a borrowed [`ffi::GhosttyString`] to owned UTF-8 (lossy).
///
/// SAFETY: `ptr` must point to `len` readable bytes for the duration of the
/// call, as guaranteed by every header function that produces a string.
pub(crate) unsafe fn string(raw: ffi::GhosttyString) -> String {
    if raw.ptr.is_null() || raw.len == 0 {
        return String::new();
    }
    // SAFETY: `ptr` points to `len` readable bytes per the string's
    // producing call; `u8` is always aligned.
    let bytes = unsafe { std::slice::from_raw_parts(raw.ptr, raw.len) };
    String::from_utf8_lossy(bytes).into_owned()
}
