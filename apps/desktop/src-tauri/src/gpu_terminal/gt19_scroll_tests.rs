use std::sync::{Arc, Mutex};

use gpu_terminal_engine::TerminalBackend;
use native::gpu_surface::{KeyModifiers, ScrollEvent, SurfaceInputEvent};
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::{EVENT_FRAME, EVENT_INPUT, EVENT_SCROLL};
use super::input::dispatch_surface_input;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window, write};
use crate::Unpoisoned;

fn attach_filled_terminal(
    window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
    line_count: usize,
) -> (f64, usize) {
    assert_eq!(
        invoke(
            window,
            "gpu_terminal_attach",
            json!({
                "terminalId": terminal_id,
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            window,
            "gpu_terminal_resize",
            json!({ "terminalId": terminal_id, "cols": 80, "rows": 24 })
        ),
        Ok(Value::Null)
    );
    let mut payload = String::with_capacity(line_count * 24);
    for i in 0..line_count {
        payload.push_str(&format!("row-{i:06} conversation text\r\n"));
    }
    assert_eq!(
        write(window, terminal_id, payload.as_bytes()),
        Ok(Value::Null)
    );
    let state = window.state::<GpuTerminalState>();
    let handle = state.manager().get(terminal_id).expect("attached session");
    let session = handle.session();
    let metrics = session.cell_metrics();
    let dpr = f64::from(metrics.dpr).max(1.0);
    let cell_h_css = f64::from(metrics.cell_height_px) / dpr;
    let base_y = session.backend().screen().base_y();
    (cell_h_css, base_y)
}

fn send_wheel(
    window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
    delta_y: f64,
    delta_mode: u8,
) {
    send_merged_wheel(window, terminal_id, delta_y, delta_mode, 1);
}

fn send_merged_wheel(
    window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
    delta_y: f64,
    delta_mode: u8,
    wheel_events: u32,
) {
    assert_eq!(
        invoke(
            window,
            "gpu_terminal_mouse",
            json!({
                "mouse": {
                    "terminalId": terminal_id,
                    "action": "scroll",
                    "button": null,
                    "clickCount": null,
                    "x": 20.0,
                    "y": 20.0,
                    "shift": false,
                    "control": false,
                    "option": false,
                    "command": false,
                    "deltaX": 0.0,
                    "deltaY": delta_y,
                    "precise": delta_mode == 0,
                    "deltaMode": delta_mode,
                    "wheelEvents": wheel_events
                }
            })
        ),
        Ok(Value::Null)
    );
}

fn viewport_offset(
    window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
) -> usize {
    let state = window.state::<GpuTerminalState>();
    let handle = state.manager().get(terminal_id).expect("attached session");
    let session = handle.session();
    session.backend().screen().viewport_y()
}

#[test]
fn gt19_scroll_sub_line_trackpad_ticks_accumulate_one_to_one_without_spurious_scrolls() {
    let (_app, window) = test_window();
    let captured_scrolls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured_scrolls);
    window.listen(EVENT_SCROLL, move |ev| {
        if let Ok(val) = serde_json::from_str::<Value>(ev.payload()) {
            sink.lock().unpoisoned().push(val);
        }
    });

    let (cell_h_css, base_y) = attach_filled_terminal(&window, "s-sub", 200);
    captured_scrolls.lock().unpoisoned().clear();

    let step = cell_h_css / 18.0;
    for _ in 0..17 {
        send_wheel(&window, "s-sub", -step, 0);
    }
    assert_eq!(viewport_offset(&window, "s-sub"), base_y);
    assert!(
        captured_scrolls.lock().unpoisoned().is_empty(),
        "sub-line ticks below one cell must not emit scroll events"
    );

    send_wheel(&window, "s-sub", -step, 0);
    assert_eq!(viewport_offset(&window, "s-sub"), base_y - 1);
    assert_eq!(captured_scrolls.lock().unpoisoned().len(), 1);
}

#[test]
fn gt19_scroll_momentum_tail_scales_proportionally_to_total_pixel_distance() {
    let (_app, window) = test_window();
    let (cell_h_css, base_y) = attach_filled_terminal(&window, "s-mom", 2_000);

    let mut total_px = 0.0_f64;
    for frame in 0..140 {
        let px = 14.0 * (-f64::from(frame) / 42.0).exp();
        total_px += px;
        send_wheel(&window, "s-mom", -px, 0);
    }
    let expected_rows = (total_px / cell_h_css).floor() as usize;
    let actual_rows = base_y - viewport_offset(&window, "s-mom");
    assert_eq!(
        actual_rows, expected_rows,
        "120Hz momentum tail must move strictly floor(total_px / cell_h_css) rows"
    );
}

#[test]
fn gt19_scroll_distance_is_invariant_between_short_and_large_scrollback() {
    let (_app, window) = test_window();
    let (short_cell_h, short_base_y) = attach_filled_terminal(&window, "s-short", 60);
    let (large_cell_h, large_base_y) = attach_filled_terminal(&window, "s-large", 50_000);
    assert!((short_cell_h - large_cell_h).abs() < f64::EPSILON);
    assert!(
        large_base_y > 5_000,
        "large buffer must exercise deep scrollback, got {large_base_y}"
    );
    assert!(
        short_base_y >= 20,
        "short buffer must have scrollback headroom, got {short_base_y}"
    );

    let deltas: [f64; 10] = [
        -2.0, -3.0, -8.0, -24.0, -18.0, -10.0, -5.0, -2.0, -1.0, -1.0,
    ];
    let total_px: f64 = deltas.iter().map(|d| d.abs()).sum();
    for &d in &deltas {
        send_wheel(&window, "s-short", d, 0);
        send_wheel(&window, "s-large", d, 0);
    }

    let short_moved = short_base_y - viewport_offset(&window, "s-short");
    let large_moved = large_base_y - viewport_offset(&window, "s-large");
    let expected = (total_px / short_cell_h).floor() as usize;
    assert_eq!(short_moved, expected);
    assert_eq!(large_moved, short_moved);
}

#[test]
fn gt19_scroll_direction_reversal_clears_fractional_remainder_immediately() {
    let (_app, window) = test_window();
    let (cell_h_css, base_y) = attach_filled_terminal(&window, "s-rev", 200);

    send_wheel(&window, "s-rev", -cell_h_css * 5.0, 0);
    assert_eq!(viewport_offset(&window, "s-rev"), base_y - 5);

    send_wheel(&window, "s-rev", -cell_h_css * 0.85, 0);
    assert_eq!(viewport_offset(&window, "s-rev"), base_y - 5);

    send_wheel(&window, "s-rev", cell_h_css, 0);
    assert_eq!(
        viewport_offset(&window, "s-rev"),
        base_y - 4,
        "reversing direction must discard prior opposite-sign fractional remainder"
    );
}

#[test]
fn gt19_scroll_dom_delta_line_and_page_modes_scroll_exact_units() {
    let (_app, window) = test_window();
    let (_cell_h_css, base_y) = attach_filled_terminal(&window, "s-units", 300);

    send_wheel(&window, "s-units", -3.0, 1);
    assert_eq!(viewport_offset(&window, "s-units"), base_y - 3);

    send_wheel(&window, "s-units", -1.0, 2);
    assert_eq!(viewport_offset(&window, "s-units"), base_y - 27);
}

#[test]
fn gt19_scroll_appkit_coarse_wheel_and_non_finite_deltas() {
    let (_app, window) = test_window();
    let (_cell_h_css, base_y) = attach_filled_terminal(&window, "s-coarse", 200);
    let state = window.state::<GpuTerminalState>();

    for delta_y in [0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "s-coarse",
            SurfaceInputEvent::Scroll(ScrollEvent {
                delta_x: 0.0,
                delta_y,
                has_precise_scrolling_deltas: true,
                x: 20.0,
                y: 20.0,
                modifiers: KeyModifiers::default(),
            }),
        );
    }
    assert_eq!(viewport_offset(&window, "s-coarse"), base_y);

    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "s-coarse",
        SurfaceInputEvent::Scroll(ScrollEvent {
            delta_x: 0.0,
            delta_y: 1.0,
            has_precise_scrolling_deltas: false,
            x: 20.0,
            y: 20.0,
            modifiers: KeyModifiers::default(),
        }),
    );
    assert_eq!(viewport_offset(&window, "s-coarse"), base_y - 3);
}

#[test]
fn gt19_scroll_to_bottom_clears_stored_fractional_remainder() {
    let (_app, window) = test_window();
    let (cell_h_css, base_y) = attach_filled_terminal(&window, "s-clear", 200);

    send_wheel(&window, "s-clear", -cell_h_css * 0.85, 0);
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_to_bottom",
            json!({ "terminalId": "s-clear" })
        ),
        Ok(Value::Null)
    );
    send_wheel(&window, "s-clear", -cell_h_css * 0.30, 0);
    assert_eq!(viewport_offset(&window, "s-clear"), base_y);
}

fn attach_mouse_tracking_terminal(
    window: &tauri::WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
) -> (f64, Arc<Mutex<Vec<Value>>>) {
    let captured_inputs: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured_inputs);
    window.listen(EVENT_INPUT, move |ev| {
        if let Ok(val) = serde_json::from_str::<Value>(ev.payload()) {
            sink.lock().unpoisoned().push(val);
        }
    });
    let (cell_h_css, _base_y) = attach_filled_terminal(window, terminal_id, 100);
    assert_eq!(
        write(window, terminal_id, b"\x1b[?1002h\x1b[?1006h"),
        Ok(Value::Null)
    );
    captured_inputs.lock().unpoisoned().clear();
    (cell_h_css, captured_inputs)
}

fn wheel_presses(inputs: &Mutex<Vec<Value>>, button: &str) -> usize {
    inputs
        .lock()
        .unpoisoned()
        .iter()
        .map(|input| {
            let bytes: Vec<u8> = input["bytes"]
                .as_array()
                .expect("bytes array")
                .iter()
                .map(|v| u8::try_from(v.as_u64().expect("byte")).expect("byte"))
                .collect();
            String::from_utf8_lossy(&bytes)
                .matches(&format!("\x1b[<{button};"))
                .count()
        })
        .sum()
}

#[test]
fn gt19_scroll_mouse_tracking_scales_ticks_under_50px_by_three_tenths() {
    let (_app, window) = test_window();
    let (cell_h_css, inputs) = attach_mouse_tracking_terminal(&window, "s-tui-ticks");
    send_wheel(&window, "s-tui-ticks", 50.0, 0);
    assert_eq!(
        wheel_presses(&inputs, "65"),
        1,
        "50 px is a full-speed wheel event"
    );
    let three_tenths_rows = (20.0 * 40.0 * 0.3 / cell_h_css).floor();
    assert_ne!(three_tenths_rows, (20.0 * 40.0 / 3.0 / cell_h_css).floor());
    for _ in 0..20 {
        send_wheel(&window, "s-tui-ticks", -40.0, 0);
    }
    assert_eq!(wheel_presses(&inputs, "64") as f64, three_tenths_rows);
}

#[test]
fn gt19_scroll_mouse_tracking_sends_at_most_one_press_per_wheel_event() {
    let (_app, window) = test_window();
    let (cell_h_css, inputs) = attach_mouse_tracking_terminal(&window, "s-tui-flick");
    send_wheel(&window, "s-tui-flick", -cell_h_css * 10_000.0, 0);
    assert_eq!(wheel_presses(&inputs, "64"), 1);
    send_wheel(&window, "s-tui-flick", 140.0, 0);
    send_wheel(&window, "s-tui-flick", 3.0, 1);
    assert_eq!(wheel_presses(&inputs, "65"), 2);
}

#[test]
fn gt19_scroll_mouse_tracking_merged_wheel_events_scroll_as_if_sent_apart() {
    let (_app, window) = test_window();
    let (cell_h_css, inputs) = attach_mouse_tracking_terminal(&window, "s-tui-merged");
    assert!(5.0 * 10.0 * 0.3 < cell_h_css);
    send_merged_wheel(&window, "s-tui-merged", -10.0 * 5.0, 0, 5);
    assert_eq!(
        wheel_presses(&inputs, "64"),
        0,
        "merged ticks under 50 px keep the 0.3 scale"
    );
    send_merged_wheel(&window, "s-tui-merged", 140.0 * 3.0, 0, 3);
    assert_eq!(wheel_presses(&inputs, "65"), 3);
}

#[test]
fn gt19_scroll_sustained_burst_emits_one_frame_per_move_and_skips_clamped_noops() {
    let (_app, window) = test_window();
    let captured_scrolls: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    let captured_frames: Arc<Mutex<usize>> = Arc::new(Mutex::new(0));
    {
        let sink = Arc::clone(&captured_scrolls);
        window.listen(EVENT_SCROLL, move |_| {
            *sink.lock().unpoisoned() += 1;
        });
    }
    {
        let sink = Arc::clone(&captured_frames);
        window.listen(EVENT_FRAME, move |_| {
            *sink.lock().unpoisoned() += 1;
        });
    }

    let (cell_h_css, base_y) = attach_filled_terminal(&window, "s-burst", 2_000);
    *captured_scrolls.lock().unpoisoned() = 0;
    *captured_frames.lock().unpoisoned() = 0;

    for _ in 0..50 {
        send_wheel(&window, "s-burst", -cell_h_css, 0);
    }
    assert_eq!(viewport_offset(&window, "s-burst"), base_y - 50);
    assert_eq!(*captured_scrolls.lock().unpoisoned(), 50);
    assert_eq!(
        *captured_frames.lock().unpoisoned(),
        50,
        "each scroll move must emit one rendered Frame event, not duplicate pre-render and post-render frames"
    );

    let stats = {
        let state = window.state::<GpuTerminalState>();
        let handle = state.manager().get("s-burst").expect("attached session");
        handle.session().frame_stats()
    };
    assert!(
        stats.rows_reused > 0 && stats.rows_shaped < 24,
        "1-line scroll should reuse shifted cached rows: {stats:?}"
    );

    send_wheel(&window, "s-burst", -cell_h_css * 5_000.0, 0);
    assert_eq!(viewport_offset(&window, "s-burst"), 0);
    *captured_scrolls.lock().unpoisoned() = 0;
    *captured_frames.lock().unpoisoned() = 0;

    for _ in 0..50 {
        send_wheel(&window, "s-burst", -cell_h_css, 0);
    }
    assert_eq!(*captured_scrolls.lock().unpoisoned(), 0);
    assert_eq!(
        *captured_frames.lock().unpoisoned(),
        0,
        "clamped no-op scrolls at top must not schedule renders or emit Frame events"
    );
}

#[test]
fn gt53_the_wheel_sends_arrows_to_a_program_on_the_alternate_screen() {
    let (_app, window) = test_window();
    let (_cell_h_css, inputs) = attach_mouse_tracking_terminal(&window, "s-alt");
    let sent = |modes: &[u8], delta_y: f64| {
        assert_eq!(write(&window, "s-alt", modes), Ok(Value::Null));
        inputs.lock().unpoisoned().clear();
        send_wheel(&window, "s-alt", delta_y, 1);
        let sent = std::mem::take(&mut *inputs.lock().unpoisoned());
        sent.into_iter()
            .map(|input| {
                assert_eq!(input.get("userInput"), Some(&json!(false)));
                input.get("bytes").cloned().unwrap_or_default()
            })
            .collect::<Vec<_>>()
    };
    let none: [Value; 0] = [];
    let at_bottom = viewport_offset(&window, "s-alt");

    assert_eq!(sent(b"\x1b[?1002l\x1b[?1049h", 1.0), [json!(b"\x1b[B")]);
    assert_eq!(sent(b"", -3.0), [json!(b"\x1b[A")]);
    assert_eq!(sent(b"\x1b[?1h", 1.0), [json!(b"\x1bOB")]);
    assert_eq!(sent(b"\x1b[?1007l", 1.0), none);
    assert_eq!(sent(b"\x1b[?1007h\x1b[?1l", -1.0), [json!(b"\x1b[A")]);

    assert_eq!(sent(b"\x1b[?1049l", -2.0), none);
    assert_eq!(viewport_offset(&window, "s-alt"), at_bottom - 2);
}
