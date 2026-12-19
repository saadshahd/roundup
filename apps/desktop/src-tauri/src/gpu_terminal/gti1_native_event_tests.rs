use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use native::gpu_surface::{KeyEvent as NativeKeyEvent, KeyModifiers, SurfaceInputEvent};
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_INPUT;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};
use crate::Unpoisoned;

fn key_down(key_code: u16, text: &str) -> SurfaceInputEvent {
    SurfaceInputEvent::KeyDown(NativeKeyEvent {
        key_code,
        modifiers: KeyModifiers::default(),
        characters: Some(text.to_owned()),
        characters_ignoring_modifiers: Some(text.to_owned()),
        is_repeat: false,
        committed_text: None,
        command_selector: None,
    })
}

#[test]
fn gti1_main_thread_input_dispatch_returns_while_another_thread_holds_the_session_lock() {
    let (_app, window) = test_window();
    let typed: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let typed = Arc::clone(&typed);
        window.listen(EVENT_INPUT, move |ev| {
            if let Ok(payload) = serde_json::from_str::<Value>(ev.payload())
                && let Ok(bytes) = serde_json::from_value::<Vec<u8>>(payload["bytes"].clone())
            {
                typed.lock().unpoisoned().push(bytes);
            }
        });
    }
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({
                "terminalId": "t1",
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    let state = window.state::<GpuTerminalState>();
    let sink = state.lanes().open(window.clone(), "t1".to_owned());
    let session = state.manager().get("t1").expect("attached session");

    let (locked_tx, locked_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let holder = std::thread::spawn(move || {
        let _render = session.lock().unpoisoned();
        let _ = locked_tx.send(());
        let _ = release_rx.recv();
    });
    locked_rx.recv().expect("holder took the session lock");

    let (returned_tx, returned_rx) = mpsc::channel();
    let appkit = std::thread::spawn(move || {
        let started = Instant::now();
        sink(SurfaceInputEvent::FocusChanged { focused: true });
        sink(key_down(0, "a"));
        sink(key_down(11, "b"));
        sink(SurfaceInputEvent::TextCommit {
            text: "c".to_owned(),
        });
        let _ = returned_tx.send(started.elapsed());
    });
    let returned = returned_rx.recv_timeout(Duration::from_secs(2));
    let _ = release_tx.send(());
    holder.join().expect("holder thread");
    appkit.join().expect("appkit thread");
    let elapsed = returned.expect("input dispatch waited on the session lock");
    assert!(
        elapsed < Duration::from_millis(100),
        "input dispatch took {elapsed:?} while the lock was held"
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    while typed.lock().unpoisoned().len() < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        *typed.lock().unpoisoned(),
        vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
        "queued input reaches the Terminal in the order it was typed"
    );
}
