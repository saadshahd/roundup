use bitflags::bitflags;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self::new(0, 0, 0, 0);
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[must_use]
    pub fn to_f32_array(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }

    #[must_use]
    pub fn with_alpha_scale(self, factor: f32) -> Self {
        let scaled = (f32::from(self.a) * factor.clamp(0.0, 1.0)).round();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let a = scaled.clamp(0.0, 255.0) as u8;
        Self { a, ..self }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ThemePalette {
    pub fg: Rgba,
    pub bg: Rgba,
    pub cursor: Rgba,
    pub selection_bg: Rgba,
    pub selection_fg: Option<Rgba>,
    pub ansi: [Rgba; 16],
}

impl Default for ThemePalette {
    fn default() -> Self {
        Self {
            fg: Rgba::rgb(220, 224, 232),
            bg: Rgba::rgb(24, 24, 32),
            cursor: Rgba::rgb(138, 180, 248),
            selection_bg: Rgba::new(82, 139, 255, 110),
            selection_fg: None,
            ansi: [
                Rgba::rgb(30, 30, 42),
                Rgba::rgb(243, 139, 168),
                Rgba::rgb(166, 227, 161),
                Rgba::rgb(249, 226, 175),
                Rgba::rgb(137, 180, 250),
                Rgba::rgb(203, 166, 247),
                Rgba::rgb(148, 226, 213),
                Rgba::rgb(186, 194, 222),
                Rgba::rgb(88, 91, 112),
                Rgba::rgb(243, 139, 168),
                Rgba::rgb(166, 227, 161),
                Rgba::rgb(249, 226, 175),
                Rgba::rgb(137, 180, 250),
                Rgba::rgb(203, 166, 247),
                Rgba::rgb(148, 226, 213),
                Rgba::rgb(235, 240, 255),
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FontConfig {
    pub family: String,
    pub size_pt: f32,
    pub line_height: f32,
    pub letter_spacing: f32,
    pub weight: u16,
    pub dpr: f32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "Menlo".to_owned(),
            size_pt: 13.0,
            line_height: 1.35,
            letter_spacing: 0.0,
            weight: 400,
            dpr: 2.0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellMetrics {
    pub cell_width_px: f32,
    pub cell_height_px: f32,
    pub baseline_px: f32,
    pub underline_offset_px: f32,
    pub underline_thickness_px: f32,
    pub strikethrough_offset_px: f32,
    pub dpr: f32,
}

bitflags! {
    #[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct CellFlags: u16 {
        const BOLD             = 1 << 0;
        const ITALIC           = 1 << 1;
        const DIM              = 1 << 2;
        const UNDERLINE        = 1 << 3;
        const DOUBLE_UNDERLINE = 1 << 4;
        const CURLY_UNDERLINE  = 1 << 5;
        const DOTTED_UNDERLINE = 1 << 6;
        const DASHED_UNDERLINE = 1 << 7;
        const STRIKETHROUGH    = 1 << 8;
        const INVERSE          = 1 << 9;
        const WIDE             = 1 << 10;
        const WIDE_SPACER      = 1 << 11;
        const SELECTED         = 1 << 12;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CellText {
    #[default]
    Empty,
    Char(char),
    Cluster(Box<str>),
}

impl CellText {
    #[must_use]
    pub fn from_char(ch: char) -> Self {
        if ch == '\0' {
            Self::Empty
        } else {
            Self::Char(ch)
        }
    }

    #[must_use]
    pub fn from_grapheme(text: &str) -> Self {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (None, _) => Self::Empty,
            (Some('\0'), None) => Self::Empty,
            (Some(c), None) => Self::Char(c),
            (Some(_), Some(_)) => Self::Cluster(text.into()),
        }
    }

    #[must_use]
    pub fn as_str<'a>(&'a self, buf: &'a mut [u8; 4]) -> &'a str {
        match self {
            Self::Empty => "",
            Self::Char(c) => c.encode_utf8(buf),
            Self::Cluster(s) => s,
        }
    }

    #[must_use]
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Empty | Self::Char(' '))
    }

    #[must_use]
    pub fn single_char(&self) -> Option<char> {
        match self {
            Self::Char(c) => Some(*c),
            Self::Empty | Self::Cluster(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RenderCell {
    pub text: CellText,
    pub fg: Rgba,
    pub bg: Rgba,
    pub underline_color: Option<Rgba>,
    pub flags: CellFlags,
}

impl RenderCell {
    #[must_use]
    pub fn blank(fg: Rgba, bg: Rgba) -> Self {
        Self {
            text: CellText::Empty,
            fg,
            bg,
            underline_color: None,
            flags: CellFlags::empty(),
        }
    }

    #[must_use]
    pub fn from_char(ch: char, fg: Rgba, bg: Rgba) -> Self {
        Self {
            text: CellText::from_char(ch),
            fg,
            bg,
            underline_color: None,
            flags: CellFlags::empty(),
        }
    }

    #[must_use]
    pub fn from_grapheme(text: &str, fg: Rgba, bg: Rgba) -> Self {
        Self {
            text: CellText::from_grapheme(text),
            fg,
            bg,
            underline_color: None,
            flags: CellFlags::empty(),
        }
    }

    #[must_use]
    pub fn with_flags(mut self, flags: CellFlags) -> Self {
        self.flags = flags;
        self
    }

    #[must_use]
    pub fn with_underline_color(mut self, color: Rgba) -> Self {
        self.underline_color = Some(color);
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderRow {
    pub row_id: [u64; 2],
    pub dirty: bool,
    pub cells: std::sync::Arc<[RenderCell]>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
    Hollow,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CursorState {
    pub col: u16,
    pub row: u16,
    pub style: CursorStyle,
    pub visible: bool,
    pub color: Rgba,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KittyImage {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KittyPlacement {
    pub image_id: u32,
    pub col: u16,
    pub row: u16,
    pub cols: u16,
    pub rows: u16,
    pub z_index: i32,
    pub src_rect: Option<[u32; 4]>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnGutterMark {
    pub start_row: u16,
    pub end_row: u16,
    pub color: Rgba,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameSnapshot {
    pub cols: u16,
    pub rows: u16,
    pub dirty: bool,
    pub theme: ThemePalette,
    pub rows_data: Vec<RenderRow>,
    pub cursor: CursorState,
    pub images: Vec<KittyImage>,
    pub placements: Vec<KittyPlacement>,
    pub gutter_marks: Vec<TurnGutterMark>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FrameStats {
    pub rows_shaped: usize,
    pub rows_reused: usize,
    pub bg_instances: usize,
    pub fg_rect_instances: usize,
    pub glyph_instances: usize,
    pub kitty_draws: usize,
}
