pub mod backend;
mod cursor_blink;
mod drawing;
mod effects;
mod events;
pub mod frame_bridge;
mod global_search;
mod link_hit;
mod manager;
pub mod osc;
mod render_hold;
pub mod screen_view;
mod screenshot;
mod session;
mod shift;
pub mod theme;
pub mod turns_ux;

use thiserror::Error;

pub use backend::{GhosttyBackend, MouseGeometry};
pub use cursor_blink::Surroundings;
pub use drawing::{Drawing, GpuTerminal};
pub use events::{
    ClipboardWriteEvent, HoverSegment, LinkHover, ProgramStatusEvent, TerminalEngineEvent,
};
pub use frame_bridge::FrameBridge;
pub use global_search::{GlobalSearchHit, GlobalSearchOptions, GlobalSearchReport};
pub use manager::GpuTerminalManager;
pub use screenshot::{ScreenshotOptions, ScreenshotResult, ScreenshotScope};
pub use session::GpuTerminalSession;
pub use theme::default_theme_palette;
pub use turns_ux::SemanticTurn;
pub use turns_ux::view::{MinimapTurn, StickyTurnHeader, TurnMinimap};

pub use ghostty_vt::{
    ClipboardLocation, GHOSTTY_MODS_SUPER, Key, KeyAction, Mods, MouseAction, MouseButton,
    ProgramStatusKind, ProgramStatusState, keys,
};
pub use gpu_renderer::{CellMetrics, FontConfig, FrameSnapshot, FrameStats, RenderError};
pub use gpu_terminal_host::contract::{
    PlayLineMatch, PrintedLink, Rgba, Screen, ScrollPlace, ScrollRange, SerializedScreen, Size,
    SurfaceRect, TerminalBackend, TerminalEvent, ThemePalette, TurnRow, ViewRows,
};
pub use gpu_terminal_host::links::{BundledSuffixes, NoSuffixes, SuffixSource};
pub use gpu_terminal_host::mac_keys::{EditingKey, KeyEvent as MacKeyEvent};
pub use gpu_terminal_host::pictures::Pictures;
pub use gpu_terminal_host::turns::SelectRange;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("vt error: {0}")]
    Vt(#[from] ghostty_vt::Error),
    #[error("render error: {0}")]
    Render(#[from] gpu_renderer::RenderError),
    #[error("terminal not found: {0}")]
    NotFound(String),
    #[error("session lock poisoned: {0}")]
    LockPoisoned(String),
    #[error("encode error: {0}")]
    Encode(String),
}
