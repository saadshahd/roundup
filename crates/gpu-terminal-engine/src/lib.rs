mod backend;
mod effects;
mod events;
mod frame_bridge;
mod global_search;
mod manager;
mod osc;
mod screen_view;
mod screenshot;
mod session;
mod theme;
mod turns_ux;

use thiserror::Error;

pub use backend::GhosttyBackend;
pub use events::{ClipboardWriteEvent, ProgramStatusEvent, TerminalEngineEvent};
pub use frame_bridge::{FrameBridge, default_theme_palette};
pub use global_search::{GlobalSearchHit, GlobalSearchOptions, GlobalSearchReport};
pub use manager::GpuTerminalManager;
pub use screenshot::{ScreenshotOptions, ScreenshotResult, ScreenshotScope};
pub use session::GpuTerminalSession;
pub use turns_ux::SemanticTurn;
pub use turns_ux::view::{MinimapTurn, StickyTurnHeader, TurnMinimap};

pub use ghostty_vt::{
    ClipboardLocation, Key, KeyAction, Mods, MouseAction, MouseButton, ProgramStatusKind,
    ProgramStatusState, keys,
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
