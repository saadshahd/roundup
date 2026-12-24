use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_FRAME;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn gt34_an_unfinished_repaint_draws_after_the_limit_with_no_further_write() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let live = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
    let glyphs = || {
        state
            .manager()
            .get("h1")
            .map_or(0, |h| h.session().frame_stats().glyph_instances)
    };
    let write = |bytes: &[u8]| {
        invoke(
            &window,
            "gpu_terminal_write",
            json!({ "terminalId": "h1", "bytes": bytes }),
        )
    };

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "h1", "rect": live, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(write(b"done"), Ok(Value::Null));
    let shown = glyphs();
    assert!(shown > 0);

    assert_eq!(write(b"\x1b[?2026h and stuck"), Ok(Value::Null));
    assert_eq!(glyphs(), shown);

    let (drawn, next_frame) = mpsc::channel();
    window.listen(EVENT_FRAME, move |_| {
        let _ = drawn.send(());
    });
    assert_eq!(next_frame.recv_timeout(Duration::from_secs(4)), Ok(()));
    assert!(glyphs() > shown);
}
