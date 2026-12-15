//! Frozen `gpu-terminal:*` webview event names and payload shapes emitted back to
//! `apps/desktop/src/terminal/nativeEmulator.ts`.

use native::gpu_surface::SurfaceInputEvent;
use serde::Serialize;

/// Frozen webview event names emitted by the native GPU terminal bridge.
pub const EVENT_INPUT: &str = "gpu-terminal:input";
pub const EVENT_LINK: &str = "gpu-terminal:link";
pub const EVENT_FRAME: &str = "gpu-terminal:frame";
pub const EVENT_ROWS: &str = "gpu-terminal:rows";
pub const EVENT_SCROLL: &str = "gpu-terminal:scroll";
pub const EVENT_FOCUS: &str = "gpu-terminal:focus";

/// Payload emitted on `gpu-terminal:input`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InputEventPayload {
    pub(super) terminal_id: String,
    pub(super) event: SurfaceInputEvent,
}

/// Payload emitted on `gpu-terminal:focus`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FocusEventPayload {
    pub(super) terminal_id: String,
    pub(super) focused: bool,
}

/// Payload emitted on `gpu-terminal:scroll`.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ScrollEventPayload {
    pub(super) terminal_id: String,
    pub(super) delta_lines: i32,
    pub(super) scroll_offset: i32,
}
