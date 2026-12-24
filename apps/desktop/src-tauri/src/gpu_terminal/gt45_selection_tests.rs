use std::sync::mpsc;
use std::time::Duration;

use native::gpu_surface::{
    KeyEvent, KeyModifiers, PointerButton, PointerEvent, PointerKind, SurfaceInputEvent,
};
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_FRAME;
use super::input::dispatch_surface_input;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn gt46_gt48_a_drag_past_the_edge_scrolls_on_its_own_and_a_key_draws_it_gone() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    let run =
        |command: &str, args: Value| assert_eq!(invoke(&window, command, args), Ok(Value::Null));
    run(
        "gpu_terminal_attach",
        json!({ "terminalId": "sel", "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 400.0 }, "dpr": 2.0 }),
    );
    run(
        "gpu_terminal_resize",
        json!({ "terminalId": "sel", "cols": 40, "rows": 4 }),
    );
    run(
        "gpu_terminal_write",
        json!({ "terminalId": "sel", "bytes": b"first\r\nr1\r\nr2\r\nr3\r\nr4\r\nr5\r\nr6" }),
    );
    let send = |event| {
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "sel",
            event,
        );
    };
    let pointer = |kind, y| {
        send(SurfaceInputEvent::Pointer(PointerEvent {
            kind,
            button: PointerButton::Left,
            x: 0.0,
            y,
            click_count: 1,
            modifiers: KeyModifiers::default(),
        }));
    };
    let (drawn, frames) = mpsc::channel();
    window.listen(EVENT_FRAME, move |event| {
        let payload = serde_json::from_str::<Value>(event.payload()).unwrap_or_default();
        let _ = drawn.send(payload["selection"].as_str().unwrap_or_default().to_owned());
    });
    let next_selection = |wanted: fn(&str) -> bool| loop {
        match frames.recv_timeout(Duration::from_secs(4)) {
            Ok(selection) if wanted(&selection) => break,
            Ok(_) => {}
            Err(error) => unreachable!("no frame drew the wanted selection: {error}"),
        }
    };

    pointer(PointerKind::Down, 30.0);
    pointer(PointerKind::Dragged, -40.0);
    next_selection(|selection| selection.starts_with("first"));
    pointer(PointerKind::Up, -40.0);

    send(SurfaceInputEvent::KeyDown(KeyEvent {
        key_code: 0,
        modifiers: KeyModifiers::default(),
        characters: Some("a".to_owned()),
        characters_ignoring_modifiers: Some("a".to_owned()),
        is_repeat: false,
        committed_text: None,
        command_selector: None,
    }));
    next_selection(str::is_empty);
}
