//! Native GPU terminal renderer powered by `wgpu`, `cosmic-text`, and `swash`.
//!
//! This crate is intentionally decoupled from `libghostty-vt` via the clean
//! snapshot data model in [`types`] so VT engines and platform surface hosts
//! can integrate independently.

mod atlas;
mod box_drawing;
mod error;
mod font;
mod kitty;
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
