//! End-to-end native GPU terminal engine fusing:
//!
//! - `ghostty-vt` (SIMD VT state, scrollback, reflow, search, selection, Kitty graphics, effects)
//! - `gpu-terminal-host` (roundup protocol parity: OSC 133 turns, OSC 7503 pictures, U365 links,
//!   play lines, Mac keys, scroll anchors, query reply suppression)
//! - `gpu-renderer` (`wgpu` Metal/Vulkan GPU renderer with `row_id`-keyed dirty-row shaping)
//!
//! This crate is 100% safe Rust (`unsafe_code = "forbid"` via workspace lints).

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

/// Errors raised by the native GPU terminal engine.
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
