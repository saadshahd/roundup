mod atlas;
mod box_drawing;
mod error;
mod font;
#[cfg(test)]
mod gt2_unit_tests;
mod kitty;
mod ligatures;
mod pipeline;
mod renderer;
mod row_paint;
mod shaper;
mod types;

pub use error::RenderError;
pub use renderer::GpuTerminalRenderer;
pub use types::{
    CellFlags, CellMetrics, CellText, CursorState, CursorStyle, FontConfig, FrameSnapshot,
    FrameStats, KittyImage, KittyPlacement, RenderCell, RenderRow, Rgba, SurfaceRect, ThemePalette,
    TurnGutterMark,
};
