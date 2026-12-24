use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tauri::{Listener, Manager, WindowEvent};

use super::events::EVENT_FRAME;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};

const TWO_PHASES: Duration = Duration::from_millis(1400);

#[test]
fn gt36_a_hidden_terminal_or_an_inactive_window_stops_the_blink() {
    let (app, window) = test_window();
    let state = window.state::<GpuTerminalState>();
    state.renders().set_reduce_motion(false);
    let call = |command: &str, payload: Value| {
        assert!(invoke(&window, command, payload).is_ok(), "{command}");
    };
    let focus = |focused: bool| {
        call(
            "gpu_terminal_focus",
            json!({ "terminalId": "b1", "focused": focused }),
        );
    };
    let show = |visible: bool| {
        let rect = json!({ "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 });
        call(
            "gpu_terminal_set_rect",
            json!({ "terminalId": "b1", "rect": rect, "dpr": 2.0, "visible": visible }),
        );
    };
    let activate = |active: bool| {
        let event = WindowEvent::Focused(active);
        super::handle_window_event(app.handle(), "main", &event, |_, _| Ok(Vec::new()));
    };
    call(
        "gpu_terminal_attach",
        json!({
            "terminalId": "b1",
            "rect": { "x": 40.0, "y": 38.0, "width": 800.0, "height": 500.0 },
            "dpr": 2.0
        }),
    );

    let (drawn, frames) = mpsc::channel();
    window.listen(EVENT_FRAME, move |_| {
        let _ = drawn.send(());
    });
    let draws_by_itself = || {
        frames.try_iter().for_each(drop);
        let started = Instant::now();
        let own = std::iter::from_fn(|| {
            let left = TWO_PHASES.saturating_sub(started.elapsed());
            frames.recv_timeout(left).ok()
        });
        own.take(2).count() == 2
    };

    focus(true);
    assert!(draws_by_itself());
    activate(false);
    assert!(!draws_by_itself());
    activate(true);
    show(false);
    focus(true);
    assert!(!draws_by_itself());
}
