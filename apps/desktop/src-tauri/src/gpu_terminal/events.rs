use tauri::{Emitter, Runtime, WebviewWindow};

use crate::diagnostics;

use super::state::SessionSnapshot;
use gpu_terminal_engine::{HoverSegment, PrintedLink, TerminalEngineEvent};

pub const EVENT_INPUT: &str = "gpu-terminal:input";
pub const EVENT_LINK: &str = "gpu-terminal:link";
pub const EVENT_HOVER: &str = "gpu-terminal:hover";
pub const EVENT_FRAME: &str = "gpu-terminal:frame";
pub const EVENT_ROWS: &str = "gpu-terminal:rows";
pub const EVENT_SCROLL: &str = "gpu-terminal:scroll";
pub const EVENT_FOCUS: &str = "gpu-terminal:focus";
pub const EVENT_APP_CHORD: &str = "gpu-terminal:app-chord";
pub const EVENT_LOST: &str = "gpu-terminal:lost";

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InputEventPayload {
    pub(super) terminal_id: String,
    pub(super) bytes: Vec<u8>,
    pub(super) user_input: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LinkEventPayload {
    pub(super) terminal_id: String,
    #[serde(flatten)]
    pub(super) printed: PrintedLink,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct HoverEventPayload {
    pub(super) terminal_id: String,
    pub(super) segments: Option<Vec<HoverSegment>>,
    pub(super) printed: Option<PrintedLink>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FrameEventPayload {
    pub(super) terminal_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(super) selection: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) drawn_writes: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(super) cursor_keys: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RowsEventPayload {
    pub(super) terminal_id: String,
    pub(super) height: f64,
    pub(super) count: usize,
    pub(super) cursor: Option<usize>,
    pub(super) cell_width: f64,
}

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

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct FocusEventPayload {
    pub(super) terminal_id: String,
    pub(super) focused: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AppChordEventPayload {
    pub(super) terminal_id: String,
    pub(super) key: String,
    pub(super) code: String,
    pub(super) repeat: bool,
    pub(super) shift: bool,
    pub(super) ctrl: bool,
    pub(super) alt: bool,
    pub(super) meta: bool,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LostEventPayload {
    pub(super) terminal_id: String,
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
            TerminalEngineEvent::HoverLink(hover) => {
                let (segments, printed) =
                    hover.map(|hover| (hover.segments, hover.printed)).unzip();
                if let Err(error) = window.emit(
                    EVENT_HOVER,
                    HoverEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        segments,
                        printed,
                    },
                ) {
                    diagnostics::failure("emit gpu-terminal hover", &error);
                }
            }
            TerminalEngineEvent::Frame => {
                if let Err(error) = window.emit(
                    EVENT_FRAME,
                    FrameEventPayload {
                        terminal_id: terminal_id.to_owned(),
                        selection: snapshot.selection.clone(),
                        drawn_writes: snapshot.drawn_writes,
                        cursor_keys: snapshot.cursor_keys,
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
            | TerminalEngineEvent::ProgramStatus(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FrameEventPayload;

    #[test]
    fn gt11_a_frame_without_a_selection_omits_it() {
        let payload = FrameEventPayload {
            terminal_id: "t".to_owned(),
            selection: String::new(),
            drawn_writes: None,
            cursor_keys: false,
        };
        assert_eq!(
            serde_json::to_value(payload).ok(),
            Some(serde_json::json!({ "terminalId": "t" }))
        );
    }
}
