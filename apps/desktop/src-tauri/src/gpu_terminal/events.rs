//! Frozen `gpu-terminal:*` webview event names, payload shapes, and emission back to
//! `apps/desktop/src/terminal/nativeEmulator.ts`.

use tauri::{Emitter, Runtime, WebviewWindow};

use crate::diagnostics;

use super::state::SessionSnapshot;
use gpu_terminal_engine::{PrintedLink, TerminalEngineEvent};

/// Frozen webview event names emitted by the native GPU terminal bridge.
pub const EVENT_INPUT: &str = "gpu-terminal:input";
pub const EVENT_LINK: &str = "gpu-terminal:link";
pub const EVENT_FRAME: &str = "gpu-terminal:frame";
pub const EVENT_ROWS: &str = "gpu-terminal:rows";
pub const EVENT_SCROLL: &str = "gpu-terminal:scroll";
pub const EVENT_FOCUS: &str = "gpu-terminal:focus";

/// Payload emitted on `gpu-terminal:input`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InputEventPayload {
    pub(super) terminal_id: String,
    pub(super) bytes: Vec<u8>,
    pub(super) user_input: bool,
}

/// Payload emitted on `gpu-terminal:link`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LinkEventPayload {
    pub(super) terminal_id: String,
    #[serde(flatten)]
    pub(super) printed: PrintedLink,
}

/// Payload emitted on `gpu-terminal:frame`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FrameEventPayload {
    pub(super) terminal_id: String,
    pub(super) selection: String,
}

/// Payload emitted on `gpu-terminal:rows`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RowsEventPayload {
    pub(super) terminal_id: String,
    pub(super) height: f64,
    pub(super) count: usize,
    pub(super) cursor: Option<usize>,
    pub(super) cell_width: f64,
}

/// Payload emitted on `gpu-terminal:scroll`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ScrollEventPayload {
    pub(super) terminal_id: String,
    pub(super) is_at_bottom: bool,
    pub(super) line: Option<usize>,
    pub(super) anchor: Option<String>,
    pub(super) visible_rows: usize,
    pub(super) total_rows: usize,
}

/// Payload emitted on `gpu-terminal:focus`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FocusEventPayload {
    pub(super) terminal_id: String,
    pub(super) focused: bool,
}

pub(super) fn emit_engine_events<R: Runtime>(
    window: &WebviewWindow<R>,
    terminal_id: &str,
    events: Vec<TerminalEngineEvent>,
    snapshot: &SessionSnapshot,
) {
    for event in events {
        match event {
            TerminalEngineEvent::Input { bytes, user_input } => {
                if bytes.is_empty() {
                    continue;
                }
                if let Err(error) = window.emit(
                    EVENT_INPUT,
                    InputEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        bytes,
                        user_input,
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal input", &error);
                }
            }
            TerminalEngineEvent::Link(printed) => {
                if let Err(error) = window.emit(
                    EVENT_LINK,
                    LinkEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        printed,
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal link", &error);
                }
            }
            TerminalEngineEvent::Frame => {
                if let Err(error) = window.emit(
                    EVENT_FRAME,
                    FrameEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        selection: snapshot.selection.clone(),
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal frame", &error);
                }
            }
            TerminalEngineEvent::Rows(rows) => {
                if let Err(error) = window.emit(
                    EVENT_ROWS,
                    RowsEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        height: rows.height,
                        count: rows.count,
                        cursor: rows.cursor,
                        cell_width: snapshot.cell_width_css,
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal rows", &error);
                }
            }
            TerminalEngineEvent::Scroll(range) => {
                let payload = ScrollEventPayload {
                    terminal_id: terminal_id.to_owned(),
                    is_at_bottom: snapshot.is_at_bottom,
                    line: snapshot.scroll_place.as_ref().map(|p| p.line),
                    anchor: snapshot.scroll_place.as_ref().map(|p| p.anchor.clone()),
                    visible_rows: range.visible_rows,
                    total_rows: range.total_rows,
                };
                if let Err(error) = window.emit(EVENT_SCROLL, payload) {
                    diagnostics::failure("emit gpu-terminal scroll", &error);
                }
            }
            TerminalEngineEvent::Focus(focused) => {
                if let Err(error) = window.emit(
                    EVENT_FOCUS,
                    FocusEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        focused,
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal focus", &error);
                }
            }
            TerminalEngineEvent::Title(_)
            | TerminalEngineEvent::Pwd(_)
            | TerminalEngineEvent::ProgramStatus(_)
            | TerminalEngineEvent::ClipboardWrite(_) => {}
        }
    }
}
