//! AppKit surface input dispatch: forwards native surface events to the invoking webview as
//! `gpu-terminal:*` events.

use std::sync::Arc;

use native::gpu_surface::{InputSink, SurfaceInputEvent};
use tauri::{Emitter, Runtime, WebviewWindow};

use crate::diagnostics;

use super::events::{EVENT_FOCUS, EVENT_INPUT, EVENT_SCROLL, FocusEventPayload, InputEventPayload, ScrollEventPayload};

pub(super) fn make_input_sink<R: Runtime>(window: WebviewWindow<R>, terminal_id: String) -> InputSink {
    Arc::new(move |event| match event {
        SurfaceInputEvent::FocusChanged { focused } => {
            if let Err(error) = window.emit(
                EVENT_FOCUS,
                FocusEventPayload {
                    terminal_id: terminal_id.clone(),
                    focused,
                },
            ) {
                diagnostics::failure("emit gpu-terminal focus", &error);
            }
        }
        SurfaceInputEvent::Scroll(scroll) => {
            let delta_lines = scroll.delta_y.round() as i32;
            if let Err(error) = window.emit(
                EVENT_SCROLL,
                ScrollEventPayload {
                    terminal_id: terminal_id.clone(),
                    delta_lines,
                    scroll_offset: 0,
                },
            ) {
                diagnostics::failure("emit gpu-terminal scroll", &error);
            }
            if let Err(error) = window.emit(
                EVENT_INPUT,
                InputEventPayload {
                    terminal_id: terminal_id.clone(),
                    event: SurfaceInputEvent::Scroll(scroll),
                },
            ) {
                diagnostics::failure("emit gpu-terminal scroll input", &error);
            }
        }
        other => {
            if let Err(error) = window.emit(
                EVENT_INPUT,
                InputEventPayload {
                    terminal_id: terminal_id.clone(),
                    event: other,
                },
            ) {
                diagnostics::failure("emit gpu-terminal input", &error);
            }
        }
    })
}
