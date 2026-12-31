use std::sync::mpsc;
use std::time::Duration;

use native::gpu_surface::{
    KeyModifiers, PointerButton, PointerEvent, PointerKind, SurfaceInputEvent,
};
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_FRAME;
use super::input::dispatch_surface_input;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

#[test]
fn gt52_left_click_lights_cursor_during_dark_blink_phase() {
    let (_app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    state.renders().set_reduce_motion(false);
    let call = |command: &str, payload: Value| {
        assert!(invoke(&window, command, payload).is_ok(), "{command}");
    };
    call(
        "gpu_terminal_attach",
        json!({
            "terminalId": "c1",
            "rect": { "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 },
            "dpr": 2.0
        }),
    );
    call(
        "gpu_terminal_focus",
        json!({ "terminalId": "c1", "focused": true }),
    );

    let handle = state.manager().get("c1").expect("c1 session");
    std::thread::sleep(Duration::from_millis(700));
    let dark_frame = handle.session().frame().expect("dark frame");
    assert!(
        !dark_frame.cursor.visible,
        "expected cursor to enter dark blink phase after 700 ms"
    );

    let (tx, frames) = mpsc::channel();
    window.listen(EVENT_FRAME, move |_| {
        let _ = tx.send(());
    });
    frames.try_iter().for_each(drop);

    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "c1",
        SurfaceInputEvent::Pointer(PointerEvent {
            kind: PointerKind::Down,
            button: PointerButton::Left,
            x: 10.0,
            y: 10.0,
            click_count: 1,
            modifiers: KeyModifiers::default(),
        }),
    );

    let lit_frame = handle.session().frame().expect("lit frame");
    assert!(
        lit_frame.cursor.visible,
        "expected left click to light cursor immediately"
    );
    assert!(
        frames.try_recv().is_ok(),
        "expected left click in dark phase to emit a rendered frame"
    );
}
