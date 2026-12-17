pub mod atlas;
pub mod box_drawing;
mod error;
mod font;
pub mod kitty;
pub mod row_paint;
pub mod shaper;
mod types;

pub use error::RenderError;
pub use types::{
    CellFlags, CellMetrics, CellText, CursorState, CursorStyle, FontConfig, FrameSnapshot,
    FrameStats, KittyImage, KittyPlacement, RenderCell, RenderRow, Rgba, SurfaceRect, ThemePalette,
    TurnGutterMark,
};
