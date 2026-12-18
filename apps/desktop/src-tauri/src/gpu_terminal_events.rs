use gpu_terminal_engine::{
    GpuTerminalSession, PrintedLink, ScrollPlace, ScrollRange, TerminalEngineEvent, ViewRows,
};
#[cfg(any(target_os = "macos", test))]
use native::SurfaceEvent;
use serde_json::{Value, json};
use std::cell::OnceCell;
use tauri::{AppHandle, Emitter, EventTarget, Runtime};

pub(crate) struct Payload {
    pub(crate) name: &'static str,
    pub(crate) body: Value,
}

pub(crate) struct Snapshot {
    pub(crate) selection: String,
    pub(crate) place: Option<ScrollPlace>,
    pub(crate) at_bottom: bool,
    pub(crate) cell_width: f64,
}

impl Snapshot {
    pub(crate) fn of(session: &GpuTerminalSession) -> Self {
        let metrics = session.cell_metrics();
        Self {
            selection: session.selection(),
            place: session.scroll_place(),
            at_bottom: session.is_at_bottom(),
            cell_width: f64::from(metrics.cell_width_px) / f64::from(metrics.dpr.max(1.0)),
        }
    }
}

fn input(id: &str, bytes: &[u8], user_input: bool) -> Payload {
    Payload {
        name: "gpu-terminal:input",
        body: json!({ "terminalId": id, "bytes": bytes, "userInput": user_input }),
    }
}

fn scroll(id: &str, range: ScrollRange, snapshot: &Snapshot) -> Payload {
    let place = snapshot.place.as_ref().filter(|_| !snapshot.at_bottom);
    Payload {
        name: "gpu-terminal:scroll",
        body: json!({
            "terminalId": id,
            "isAtBottom": snapshot.at_bottom,
            "line": place.map(|place| place.line),
            "anchor": place.map(|place| place.anchor.as_str()),
            "visibleRows": range.visible_rows,
            "totalRows": range.total_rows,
        }),
    }
}

fn rows(id: &str, rows: ViewRows, snapshot: &Snapshot) -> Payload {
    Payload {
        name: "gpu-terminal:rows",
        body: json!({
            "terminalId": id,
            "height": rows.height,
            "count": rows.count,
            "cursor": rows.cursor,
            "cellWidth": snapshot.cell_width,
        }),
    }
}

fn link(id: &str, printed: &PrintedLink) -> Payload {
    Payload {
        name: "gpu-terminal:link",
        body: json!({ "terminalId": id, "printed": printed }),
    }
}

pub(crate) fn payloads(
    id: &str,
    events: &[TerminalEngineEvent],
    snapshot: &dyn Fn() -> Snapshot,
) -> Vec<Payload> {
    let taken = OnceCell::new();
    let snap = || taken.get_or_init(snapshot);
    let mut out = Vec::new();
    for event in events {
        match event {
            TerminalEngineEvent::Input { bytes, user_input } => {
                out.push(input(id, bytes, *user_input));
            }
            TerminalEngineEvent::Link(printed) => out.push(link(id, printed)),
            TerminalEngineEvent::Frame => out.push(Payload {
                name: "gpu-terminal:frame",
                body: json!({ "terminalId": id, "selection": snap().selection }),
            }),
            TerminalEngineEvent::Rows(view) => out.push(rows(id, *view, snap())),
            TerminalEngineEvent::Scroll(range) => out.push(scroll(id, *range, snap())),
            TerminalEngineEvent::Focus(focused) => out.push(Payload {
                name: "gpu-terminal:focus",
                body: json!({ "terminalId": id, "focused": focused }),
            }),
            TerminalEngineEvent::Title(_)
            | TerminalEngineEvent::Pwd(_)
            | TerminalEngineEvent::ProgramStatus(_)
            | TerminalEngineEvent::ClipboardWrite(_) => {}
        }
    }
    out
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn surface_payload(id: &str, event: &SurfaceEvent) -> Payload {
    match event {
        SurfaceEvent::Text(text) => input(id, text.as_bytes(), true),
        SurfaceEvent::Bytes(bytes) => input(id, bytes.as_bytes(), true),
        SurfaceEvent::Focus(focused) => Payload {
            name: "gpu-terminal:focus",
            body: json!({ "terminalId": id, "focused": focused }),
        },
    }
}

pub(crate) fn emit<R: Runtime>(app: &AppHandle<R>, webview: &str, payloads: Vec<Payload>) {
    for payload in payloads {
        if let Err(error) = app.emit_to(EventTarget::webview(webview), payload.name, payload.body) {
            log::warn!(target: "roundup::shell", "gpu terminal event {}: {error}", payload.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gt4_e_surface_keys_become_input_and_focus_becomes_a_focus_event() {
        let key = surface_payload("t1", &SurfaceEvent::Bytes("\x1b[A"));
        assert_eq!(key.name, "gpu-terminal:input");
        assert_eq!(
            key.body,
            json!({ "terminalId": "t1", "bytes": [27, 91, 65], "userInput": true })
        );
        let focus = surface_payload("t1", &SurfaceEvent::Focus(true));
        assert_eq!(focus.name, "gpu-terminal:focus");
        assert_eq!(focus.body, json!({ "terminalId": "t1", "focused": true }));
    }
}
