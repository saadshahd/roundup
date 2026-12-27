use std::sync::{Arc, Mutex};

use native::gpu_surface::{
    KeyEvent as NativeKeyEvent, KeyModifiers, PointerButton, PointerEvent, PointerKind,
    SurfaceInputEvent,
};
use serde_json::{Value, json};
use tauri::{Listener, WebviewWindow};

use super::input::dispatch_surface_input;
use super::*;
use crate::Unpoisoned;

pub(super) fn invoke(
    window: &WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    body: Value,
) -> Result<Value, Value> {
    send(
        window,
        cmd,
        tauri::ipc::InvokeBody::Json(body),
        Default::default(),
    )
}

pub(super) fn write(
    window: &WebviewWindow<tauri::test::MockRuntime>,
    terminal_id: &str,
    bytes: &[u8],
) -> Result<Value, Value> {
    let mut headers = tauri::http::HeaderMap::new();
    let encoded =
        percent_encoding::utf8_percent_encode(terminal_id, percent_encoding::NON_ALPHANUMERIC);
    match encoded.to_string().parse() {
        Ok(value) => headers.insert("terminal-id", value),
        Err(err) => unreachable!("percent-encoded header: {err}"),
    };
    send(
        window,
        "gpu_terminal_write",
        tauri::ipc::InvokeBody::Raw(bytes.to_vec()),
        headers,
    )
    .map(|write| {
        assert!(write.is_u64(), "a write answers with its number: {write}");
        Value::Null
    })
}

fn send(
    window: &WebviewWindow<tauri::test::MockRuntime>,
    cmd: &str,
    body: tauri::ipc::InvokeBody,
    headers: tauri::http::HeaderMap,
) -> Result<Value, Value> {
    let response = tauri::test::get_ipc_response(
        window,
        tauri::webview::InvokeRequest {
            cmd: format!("plugin:{PLUGIN_NAME}|{cmd}"),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: match "tauri://localhost".parse() {
                Ok(url) => url,
                Err(err) => unreachable!("valid static url: {err}"),
            },
            body,
            headers,
            invoke_key: tauri::test::INVOKE_KEY.into(),
        },
    )?;
    match response {
        tauri::ipc::InvokeResponseBody::Json(raw) => Ok(match serde_json::from_str(&raw) {
            Ok(val) => val,
            Err(err) => unreachable!("valid ipc json: {err}"),
        }),
        tauri::ipc::InvokeResponseBody::Raw(_) => Ok(Value::Null),
    }
}

pub(super) fn test_window() -> (
    tauri::App<tauri::test::MockRuntime>,
    WebviewWindow<tauri::test::MockRuntime>,
) {
    let app = match tauri::test::mock_builder()
        .plugin(plugin())
        .build(crate::context())
    {
        Ok(app) => app,
        Err(err) => unreachable!("mock app build failed: {err}"),
    };
    let window = match tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default())
        .build()
    {
        Ok(w) => w,
        Err(err) => unreachable!("mock window build failed: {err}"),
    };
    (app, window)
}

#[test]
fn gt3_gt4_gt8_all_twenty_one_gpu_terminal_commands_and_real_engine_roundtrip() {
    let (_app, window) = test_window();
    let rect = json!({ "x": 120.0, "y": 40.0, "width": 900.0, "height": 600.0 });
    let rgba = json!({ "r": 24, "g": 26, "b": 30, "a": 255 });
    let theme = json!({
        "fg": { "r": 235, "g": 238, "b": 242, "a": 255 },
        "bg": rgba,
        "cursor": { "r": 92, "g": 199, "b": 181, "a": 255 },
        "selectionBg": { "r": 60, "g": 90, "b": 120, "a": 160 },
        "selectionFg": null,
        "ansi": vec![rgba; 16],
    });

    let captured_inputs: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_links: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_rows: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_scrolls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_frames: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));

    {
        let sink = Arc::clone(&captured_inputs);
        window.listen(events::EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&captured_links);
        window.listen(events::EVENT_LINK, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&captured_rows);
        window.listen(events::EVENT_ROWS, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&captured_scrolls);
        window.listen(events::EVENT_SCROLL, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&captured_frames);
        window.listen(events::EVENT_FRAME, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    let fitted = invoke(
        &window,
        "gpu_terminal_set_rect",
        json!({ "terminalId": "t1", "rect": rect, "dpr": 2.0, "visible": true }),
    );
    match fitted {
        Ok(fitted) => {
            assert!(
                fitted["cols"].as_u64().is_some_and(|cols| cols >= 2)
                    && fitted["rows"].as_u64().is_some_and(|rows| rows >= 1),
                "set_rect returns the proposed grid, got {fitted}"
            );
        }
        Err(err) => unreachable!("set_rect failed: {err}"),
    }
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_resize",
            json!({ "terminalId": "t1", "cols": 80, "rows": 12 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_theme",
            json!({ "terminalId": "t1", "theme": theme })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_font",
            json!({ "terminalId": "t1", "font": { "family": "Absent, 'Fira Code'", "size": 13.0, "lineHeight": 1.35, "weight": 600, "letterSpacing": 1.5 } })
        ),
        Ok(json!(["Absent"]))
    );
    let font = window
        .state::<state::GpuTerminalState>()
        .require_session("t1")
        .map(|terminal| terminal.session().font().clone());
    assert_eq!(
        font.map(|font| (font.weight, font.letter_spacing)),
        Ok((600, 1.5))
    );

    let mut stream = String::new();
    for i in 0..20 {
        stream.push_str(&format!("history line {i:02}\r\n"));
    }
    stream.push_str("\x1b]7;file://localhost/tmp/w2b\x07");
    stream.push_str("\x1b]133;A\x07$ \x1b]133;B\x07cargo test\x1b]133;C\x07\r\n");
    stream.push_str("visit example.com/docs needle\r\n");
    stream.push_str("\x1b]133;D;0\x07");
    stream.push_str("\x1b[?2004h");

    assert_eq!(write(&window, "t1", stream.as_bytes()), Ok(Value::Null));

    let serialized = invoke(
        &window,
        "gpu_terminal_serialize",
        json!({ "terminalId": "t1" }),
    );
    let serialized_val = match serialized {
        Ok(v) => v,
        Err(err) => unreachable!("serialize failed: {err}"),
    };
    assert_eq!(serialized_val["cols"], json!(80));
    assert_eq!(serialized_val["rows"], json!(12));
    assert!(
        serialized_val["data"]
            .as_str()
            .is_some_and(|s| s.contains("cargo test") && s.contains("example.com/docs")),
        "expected serialized VT screen to contain written text: {serialized_val}"
    );

    let turns = match invoke(&window, "gpu_terminal_turns", json!({ "terminalId": "t1" })) {
        Ok(v) => v,
        Err(err) => unreachable!("turns failed: {err}"),
    };
    assert_eq!(turns.as_array().map(Vec::len), Some(1), "turns={turns}");
    assert_eq!(turns[0]["command"], json!("cargo test"));
    assert_eq!(turns[0]["exit"], json!(0));
    assert_eq!(turns[0]["cwd"], json!("/tmp/w2b"));

    let turn_sel = match invoke(
        &window,
        "gpu_terminal_select_turn",
        json!({ "terminalId": "t1", "index": 0, "extend": false }),
    ) {
        Ok(v) => v,
        Err(err) => unreachable!("select_turn failed: {err}"),
    };
    assert!(
        turn_sel.as_str().is_some_and(|s| s.contains("cargo test")),
        "expected turn selection to include command: {turn_sel}"
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_selection",
            json!({ "terminalId": "t1" })
        ),
        Ok(turn_sel)
    );

    let play = match invoke(
        &window,
        "gpu_terminal_play_lines",
        json!({ "terminalId": "t1", "printed": ["cargo test"] }),
    ) {
        Ok(v) => v,
        Err(err) => unreachable!("play_lines failed: {err}"),
    };
    assert_eq!(play.as_array().map(Vec::len), Some(1), "play={play}");
    assert_eq!(play[0]["command"], json!("cargo test"));

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll",
            json!({ "terminalId": "t1", "deltaLines": -10 })
        ),
        Ok(Value::Null)
    );
    let saved_place = match invoke(
        &window,
        "gpu_terminal_scroll_place",
        json!({ "terminalId": "t1" }),
    ) {
        Ok(v) => v,
        Err(err) => unreachable!("scroll_place failed: {err}"),
    };
    assert!(
        saved_place.is_object(),
        "expected scrolled-up ScrollPlace object, got {saved_place}"
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_to_bottom",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_place",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_restore_scroll",
            json!({ "terminalId": "t1", "place": saved_place })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_reserved_keys",
            json!({ "terminalId": "t1", "keys": { "nextKey": false, "chords": [{ "key": "Digit1", "shift": false, "control": false, "option": true, "command": false }] } })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_place",
            json!({ "terminalId": "t1" })
        ),
        Ok(saved_place)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_to_bottom",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_paste",
            json!({ "terminalId": "t1", "text": "hello paste" })
        ),
        Ok(Value::Null)
    );
    {
        let inputs = captured_inputs.lock().unpoisoned();
        let expected: Vec<u8> = b"\x1b[200~hello paste\x1b[201~".to_vec();
        assert!(
            inputs.iter().any(|ev| {
                ev["terminalId"] == json!("t1")
                    && ev["userInput"] == json!(true)
                    && ev["bytes"] == json!(expected)
            }),
            "expected bracketed paste gpu-terminal:input payload, got {inputs:?}"
        );
    }

    let state = window.state::<state::GpuTerminalState>();
    let send = |event| {
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "t1",
            event,
        );
    };
    send(SurfaceInputEvent::KeyDown(NativeKeyEvent {
        key_code: 8,
        modifiers: KeyModifiers {
            control: true,
            ..KeyModifiers::default()
        },
        characters: Some("\x03".to_owned()),
        characters_ignoring_modifiers: Some("c".to_owned()),
        is_repeat: false,
        committed_text: None,
        command_selector: None,
    }));
    send(SurfaceInputEvent::KeyDown(NativeKeyEvent {
        key_code: 36,
        modifiers: KeyModifiers {
            shift: true,
            ..KeyModifiers::default()
        },
        characters: Some("\r".to_owned()),
        characters_ignoring_modifiers: Some("\r".to_owned()),
        is_repeat: false,
        committed_text: None,
        command_selector: None,
    }));
    for (key_code, characters) in [(51u16, "\u{7f}"), (36, "\r")] {
        send(SurfaceInputEvent::KeyDown(NativeKeyEvent {
            key_code,
            modifiers: KeyModifiers::default(),
            characters: Some(characters.to_owned()),
            characters_ignoring_modifiers: Some(characters.to_owned()),
            is_repeat: false,
            committed_text: None,
            command_selector: None,
        }));
    }
    send(SurfaceInputEvent::KeyDown(NativeKeyEvent {
        key_code: 11,
        modifiers: KeyModifiers {
            option: true,
            ..KeyModifiers::default()
        },
        characters: Some("∫".to_owned()),
        characters_ignoring_modifiers: Some("b".to_owned()),
        is_repeat: false,
        committed_text: None,
        command_selector: None,
    }));
    send(SurfaceInputEvent::TextCommit {
        text: "日本".to_owned(),
    });
    {
        let inputs = captured_inputs.lock().unpoisoned();
        assert!(
            inputs.iter().any(|ev| ev["bytes"] == json!([3u8])),
            "expected Ctrl+C -> [0x03] in gpu-terminal:input: {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!([0x1bu8, b'\r'])),
            "expected Shift+Enter -> ESC CR in gpu-terminal:input: {inputs:?}"
        );
        assert!(
            inputs.iter().any(|ev| ev["bytes"] == json!([0x7fu8])),
            "expected Backspace -> DEL in gpu-terminal:input: {inputs:?}"
        );
        assert!(
            inputs.iter().any(|ev| ev["bytes"] == json!([0x0du8])),
            "expected Enter -> CR in gpu-terminal:input: {inputs:?}"
        );
        assert!(
            inputs.iter().any(|ev| ev["bytes"] == json!([0x1bu8, b'b'])),
            "expected Option+B -> ESC b in gpu-terminal:input: {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!("日本".as_bytes())),
            "expected CJK TextCommit UTF-8 bytes in gpu-terminal:input: {inputs:?}"
        );
    }

    let (cell_w_css, cell_h_css, link_row) = {
        let Some(handle) = state.manager().get("t1") else {
            unreachable!("session t1 must exist");
        };
        let session = handle.session();
        let metrics = session.cell_metrics();
        let dpr = f64::from(metrics.dpr).max(1.0);
        let mut found_row = None;
        let screen = gpu_terminal_engine::TerminalBackend::screen(session.backend());
        let vp = screen.viewport_y();
        for r in 0..12 {
            if let Some(line) = screen.line_trimmed(vp + r)
                && line.contains("example.com/docs")
            {
                found_row = Some(r);
                break;
            }
        }
        (
            f64::from(metrics.cell_width_px) / dpr,
            f64::from(metrics.cell_height_px) / dpr,
            found_row.unwrap_or(0),
        )
    };
    for kind in [PointerKind::Down, PointerKind::Up] {
        send(SurfaceInputEvent::Pointer(PointerEvent {
            kind,
            button: PointerButton::Left,
            x: 6.0 + 10.0 * cell_w_css,
            y: 3.0 + (link_row as f64 + 0.5) * cell_h_css,
            click_count: 1,
            modifiers: KeyModifiers::default(),
        }));
    }
    {
        let links = captured_links.lock().unpoisoned();
        assert!(
            links.iter().any(|ev| {
                ev["terminalId"] == json!("t1")
                    && ev["kind"] == json!("path")
                    && ev["path"] == json!("example.com/docs")
            }),
            "expected bare-domain gpu-terminal:link event via BundledSuffixes, got {links:?}"
        );
    }

    {
        let rows_events = captured_rows.lock().unpoisoned();
        assert!(
            rows_events.iter().any(|ev| {
                ev["terminalId"] == json!("t1")
                    && ev["height"].as_f64().is_some_and(|h| h > 0.0)
                    && ev["count"] == json!(12)
                    && ev["cellWidth"].as_f64().is_some_and(|w| w > 0.0)
            }),
            "expected aligned gpu-terminal:rows payload, got {rows_events:?}"
        );
        let scroll_events = captured_scrolls.lock().unpoisoned();
        assert!(
            scroll_events.iter().any(|ev| {
                ev["terminalId"] == json!("t1")
                    && ev["isAtBottom"] == json!(false)
                    && ev["visibleRows"] == json!(12)
                    && ev["totalRows"].as_u64().is_some_and(|t| t > 12)
            }),
            "expected aligned gpu-terminal:scroll payload, got {scroll_events:?}"
        );
        let frame_events = captured_frames.lock().unpoisoned();
        assert!(
            frame_events
                .iter()
                .any(|ev| ev["terminalId"] == json!("t1")),
            "expected gpu-terminal:frame payload, got {frame_events:?}"
        );
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_focus",
            json!({ "terminalId": "t1", "focused": true })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_set_pictures",
            json!({ "terminalId": "t1", "pictures": { "p1": "/tmp/pic.png" } })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        state
            .manager()
            .with_session("t1", |s| s.resolve_picture_path("p1").map(str::to_owned))
            .ok()
            .flatten()
            .as_deref(),
        Some("/tmp/pic.png")
    );
    assert_eq!(
        invoke(&window, "gpu_terminal_reset", json!({ "terminalId": "t1" })),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(&window, "gpu_terminal_turns", json!({ "terminalId": "t1" })),
        Ok(json!([]))
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_detach",
            json!({ "terminalId": "t1" })
        ),
        Ok(Value::Null)
    );
    assert!(
        invoke(
            &window,
            "gpu_terminal_serialize",
            json!({ "terminalId": "t1" })
        )
        .is_err(),
        "detached surface must reject subsequent calls"
    );
}

#[test]
fn gt4b_app_chord_event_reaches_the_webview_shortcut_handler_with_the_pressed_key() {
    let (_app, window) = test_window();
    let chords: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&chords);
    window.listen(events::EVENT_APP_CHORD, move |ev| {
        if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
            sink.lock().unpoisoned().push(v);
        }
    });
    let state = window.state::<state::GpuTerminalState>();
    for (key_code, key) in [(3_u16, "f"), (24, "="), (29, "0")] {
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "t1",
            SurfaceInputEvent::AppChord(NativeKeyEvent {
                key_code,
                modifiers: KeyModifiers {
                    command: true,
                    ..KeyModifiers::default()
                },
                characters: Some(key.to_owned()),
                characters_ignoring_modifiers: Some(key.to_owned()),
                is_repeat: true,
                committed_text: None,
                command_selector: None,
            }),
        );
    }
    let seen = chords.lock().unpoisoned().clone();
    assert!(seen.iter().all(|ev| ev["repeat"] == true));
    let keys: Vec<_> = seen.iter().map(|ev| ev["key"].clone()).collect();
    assert_eq!(keys, [json!("f"), json!("="), json!("0")]);
    assert!(
        seen.iter()
            .all(|ev| ev["meta"] == json!(true) && ev["terminalId"] == json!("t1"))
    );
}

#[test]
fn gt4_gt6_gpu_terminal_mouse_acl_drag_hover_wheel_and_option_keys() {
    let (_app, window) = test_window();
    let rect = json!({ "x": 0.0, "y": 0.0, "width": 800.0, "height": 400.0 });

    let captured_inputs: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_frames: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&captured_inputs);
        window.listen(events::EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }
    {
        let sink = Arc::clone(&captured_frames);
        window.listen(events::EVENT_FRAME, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload()) {
                sink.lock().unpoisoned().push(v);
            }
        });
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({ "terminalId": "m1", "rect": rect, "dpr": 2.0 })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_resize",
            json!({ "terminalId": "m1", "cols": 80, "rows": 10 })
        ),
        Ok(Value::Null)
    );

    let mut content = String::new();
    for i in 0..20 {
        content.push_str(&format!("line-{i:02} alpha beta\r\n"));
    }
    content.push_str("\x1b[2J\x1b[Hhello world\r\n");
    assert_eq!(write(&window, "m1", content.as_bytes()), Ok(Value::Null));

    let state = window.state::<state::GpuTerminalState>();
    let (cell_w_css, cell_h_css) = {
        let Some(handle) = state.manager().get("m1") else {
            unreachable!("session m1 must exist");
        };
        let session = handle.session();
        let m = session.cell_metrics();
        let dpr = f64::from(m.dpr).max(1.0);
        (
            f64::from(m.cell_width_px) / dpr,
            f64::from(m.cell_height_px) / dpr,
        )
    };

    let frames_before_hover = captured_frames.lock().unpoisoned().len();
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            json!({
                "mouse": {
                    "terminalId": "m1",
                    "action": "move",
                    "button": -1,
                    "clickCount": 0,
                    "x": 6.0 + 1.0 * cell_w_css,
                    "y": 3.0 + 0.5 * cell_h_css,
                    "shift": false,
                    "control": false,
                    "option": false,
                    "command": false,
                    "deltaX": null,
                    "deltaY": null,
                    "precise": null
                }
            })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        captured_frames.lock().unpoisoned().len(),
        frames_before_hover,
        "hover move must not schedule a redundant GPU frame"
    );

    for (action, col) in [("down", 0.5), ("move", 5.5), ("up", 5.5)] {
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_mouse",
                json!({
                    "mouse": {
                        "terminalId": "m1",
                        "action": action,
                        "button": 0,
                        "clickCount": 1,
                        "x": 6.0 + col * cell_w_css,
                        "y": 3.0 + 0.5 * cell_h_css,
                        "shift": false,
                        "control": false,
                        "option": false,
                        "command": false,
                        "deltaX": null,
                        "deltaY": null,
                        "precise": null
                    }
                })
            ),
            Ok(Value::Null)
        );
    }
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_selection",
            json!({ "terminalId": "m1" })
        ),
        Ok(json!("hello"))
    );

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            json!({
                "mouse": {
                    "terminalId": "m1",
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
                    "deltaY": -cell_h_css * 5.0,
                    "precise": true
                }
            })
        ),
        Ok(Value::Null)
    );
    let scrolled_place = invoke(
        &window,
        "gpu_terminal_scroll_place",
        json!({ "terminalId": "m1" }),
    );
    assert!(
        scrolled_place.as_ref().is_ok_and(Value::is_object),
        "negative DOM deltaY must scroll up into history, got {scrolled_place:?}"
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_mouse",
            json!({
                "mouse": {
                    "terminalId": "m1",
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
                    "deltaY": cell_h_css * 20.0,
                    "precise": true
                }
            })
        ),
        Ok(Value::Null)
    );
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_scroll_place",
            json!({ "terminalId": "m1" })
        ),
        Ok(Value::Null),
        "positive DOM deltaY must scroll back down to bottom"
    );

    assert_eq!(
        write(&window, "m1", b"\x1b[?1002h\x1b[?1006h"),
        Ok(Value::Null)
    );
    captured_inputs.lock().unpoisoned().clear();
    for (action, col) in [("down", 1.5), ("move", 3.5), ("up", 3.5)] {
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_mouse",
                json!({
                    "mouse": {
                        "terminalId": "m1",
                        "action": action,
                        "button": 0,
                        "clickCount": 1,
                        "x": 6.0 + col * cell_w_css,
                        "y": 3.0 + 0.5 * cell_h_css,
                        "shift": false,
                        "control": false,
                        "option": false,
                        "command": false,
                        "deltaX": null,
                        "deltaY": null,
                        "precise": null
                    }
                })
            ),
            Ok(Value::Null)
        );
    }
    for delta_y in [-cell_h_css * 3.0, cell_h_css * 3.0] {
        assert_eq!(
            invoke(
                &window,
                "gpu_terminal_mouse",
                json!({
                    "mouse": {
                        "terminalId": "m1",
                        "action": "scroll",
                        "button": null,
                        "clickCount": null,
                        "x": 6.0 + 1.5 * cell_w_css,
                        "y": 3.0 + 0.5 * cell_h_css,
                        "shift": false,
                        "control": false,
                        "option": false,
                        "command": false,
                        "deltaX": 0.0,
                        "deltaY": delta_y,
                        "precise": true
                    }
                })
            ),
            Ok(Value::Null)
        );
    }
    {
        let inputs = captured_inputs.lock().unpoisoned();
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!(b"\x1b[<0;2;1M")),
            "expected SGR press at (2,1), got {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!(b"\x1b[<32;4;1M")),
            "expected SGR drag motion at (4,1), got {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!(b"\x1b[<0;4;1m")),
            "expected SGR release at (4,1), got {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!(b"\x1b[<64;2;1M")),
            "expected SGR wheel-up (64) on negative DOM deltaY, got {inputs:?}"
        );
        assert!(
            inputs
                .iter()
                .any(|ev| ev["bytes"] == json!(b"\x1b[<65;2;1M")),
            "expected SGR wheel-down (65) on positive DOM deltaY, got {inputs:?}"
        );
    }

    captured_inputs.lock().unpoisoned().clear();
    let opt = KeyModifiers {
        option: true,
        ..KeyModifiers::default()
    };
    let opt_shift = KeyModifiers {
        option: true,
        shift: true,
        ..KeyModifiers::default()
    };
    let key_cases: &[(u16, KeyModifiers, &str, &str, &[u8])] = &[
        (14, opt, "", "e", b"\x1be"),
        (11, opt, "\u{222b}", "b", "\u{222b}".as_bytes()),
        (36, opt, "\r", "\r", b"\x1b\r"),
        (52, opt, "\r", "\r", b"\x1b\r"),
        (52, KeyModifiers::default(), "\r", "\r", b"\r"),
        (
            52,
            KeyModifiers {
                shift: true,
                ..KeyModifiers::default()
            },
            "\r",
            "\r",
            b"\x1b\r",
        ),
        (48, opt, "\t", "\t", b"\x1b\t"),
        (126, opt, "\u{f700}", "\u{f700}", b"\x1b[1;3A"),
        (125, opt, "\u{f701}", "\u{f701}", b"\x1b[1;3B"),
        (117, opt, "\u{f728}", "\u{f728}", b"\x1b[3;3~"),
        (123, opt_shift, "\u{f702}", "\u{f702}", b"\x1b[1;4D"),
        (124, opt_shift, "\u{f703}", "\u{f703}", b"\x1b[1;4C"),
    ];
    for &(key_code, modifiers, chars, no_mods, expected) in key_cases {
        captured_inputs.lock().unpoisoned().clear();
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "m1",
            SurfaceInputEvent::KeyDown(NativeKeyEvent {
                key_code,
                modifiers,
                characters: Some(chars.to_owned()),
                characters_ignoring_modifiers: Some(no_mods.to_owned()),
                is_repeat: false,
                committed_text: (key_code == 11).then(|| chars.to_owned()),
                command_selector: None,
            }),
        );
        let inputs = captured_inputs.lock().unpoisoned();
        assert!(
            inputs.iter().any(|ev| ev["bytes"] == json!(expected)),
            "keycode={key_code} mods={modifiers:?}: expected {expected:?}, got {inputs:?}"
        );
    }

    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_detach",
            json!({ "terminalId": "m1" })
        ),
        Ok(Value::Null)
    );
}
