use std::sync::{Arc, Mutex};

use native::gpu_surface::SurfaceInputEvent;
use serde_json::{Value, json};
use tauri::{Listener, Manager};

use super::events::EVENT_INPUT;
use super::input::dispatch_surface_input;
use super::state::GpuTerminalState;
use super::tests::{invoke, test_window};
use crate::Unpoisoned;

#[test]
fn u418_a_gpu_pasted_image_pastes_its_saved_path() {
    let (_app, window) = test_window();
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({
                "terminalId": "p1",
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    let inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&inputs);
        window.listen(EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload())
                && let Ok(bytes) = serde_json::from_value::<Vec<u8>>(v["bytes"].clone())
            {
                sink.lock().unpoisoned().push(bytes);
            }
        });
    }
    let png = b"\x89PNG\r\n\x1a\nu418".to_vec();
    let state = window.state::<GpuTerminalState>();
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "p1",
        SurfaceInputEvent::PasteImage { png: png.clone() },
    );

    let inputs = inputs.lock().unpoisoned();
    assert_eq!(inputs.len(), 1, "one paste per ⌘V, got {inputs:?}");
    let text = String::from_utf8_lossy(&inputs[0]).into_owned();
    let quoted = text
        .trim_start_matches("\x1b[200~")
        .trim_end_matches("\x1b[201~");
    let path = quoted
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix("' "))
        .unwrap_or_else(|| panic!("expected a quoted path and one space, got {quoted:?}"));
    let saved = std::fs::read(path);
    let _ = std::fs::remove_file(path);
    assert!(
        path.contains("/roundup-pasted/pasted-") && path.ends_with(".png"),
        "expected U418's cache file, got {path}"
    );
    assert_eq!(saved.ok(), Some(png));
}

#[test]
fn u7659a_gpu_pasted_files_paste_their_paths_and_image_copies() {
    let (_app, window) = test_window();
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({
                "terminalId": "f1",
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    let inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&inputs);
        window.listen(EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload())
                && let Ok(bytes) = serde_json::from_value::<Vec<u8>>(v["bytes"].clone())
            {
                sink.lock().unpoisoned().push(bytes);
            }
        });
    }
    let folder = tempfile::tempdir().expect("temp folder");
    let image = folder.path().join("Shot.PNG");
    let notes = folder.path().join("it's notes.txt");
    std::fs::write(&image, b"u7659a").expect("image written");
    std::fs::write(&notes, b"notes").expect("notes written");
    let state = window.state::<GpuTerminalState>();
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "f1",
        SurfaceInputEvent::PasteFiles {
            paths: vec![image.display().to_string(), notes.display().to_string()],
        },
    );

    let inputs = inputs.lock().unpoisoned();
    assert_eq!(inputs.len(), 1, "one paste per ⌘V, got {inputs:?}");
    let text = String::from_utf8_lossy(&inputs[0]).into_owned();
    let quoted = text
        .trim_start_matches("\x1b[200~")
        .trim_end_matches("\x1b[201~");
    let notes_quoted = format!("'{}' ", notes.display().to_string().replace('\'', "'\\''"));
    let copy = quoted
        .strip_suffix(&notes_quoted)
        .and_then(|rest| rest.strip_prefix('\''))
        .and_then(|rest| rest.strip_suffix("' "))
        .unwrap_or_else(|| panic!("expected the image copy then the notes path, got {quoted:?}"));
    let saved = std::fs::read(copy);
    let _ = std::fs::remove_file(copy);
    assert!(
        copy.contains("/roundup-pasted/pasted-") && copy.ends_with(".png"),
        "expected U7659a's copy, got {copy}"
    );
    assert_eq!(saved.ok(), Some(b"u7659a".to_vec()));
}

fn pasted_files_matching(owns: impl Fn(&[u8]) -> bool) -> usize {
    dirs::cache_dir()
        .and_then(|cache| std::fs::read_dir(cache.join("roundup-pasted")).ok())
        .map_or(0, |entries| {
            entries
                .flatten()
                .filter_map(|entry| std::fs::read(entry.path()).ok())
                .filter(|bytes| owns(bytes))
                .count()
        })
}

#[test]
fn u418b_an_exited_terminal_saves_nothing() {
    let (_app, window) = test_window();
    let folder = tempfile::tempdir().expect("temp folder");
    let image = folder.path().join("Shot.png");
    std::fs::write(&image, b"u418b-exited-marker").expect("image written");
    let state = window.state::<GpuTerminalState>();
    for event in [
        SurfaceInputEvent::PasteImage {
            png: b"\x89PNG\r\n\x1a\nu418b-exited-marker".to_vec(),
        },
        SurfaceInputEvent::PasteFiles {
            paths: vec![image.display().to_string()],
        },
    ] {
        dispatch_surface_input(
            &window,
            state.manager(),
            state.renders(),
            state.scrolls(),
            "gone",
            event,
        );
    }
    assert_eq!(
        pasted_files_matching(|bytes| bytes
            .windows(b"u418b-exited-marker".len())
            .any(|w| w == b"u418b-exited-marker")),
        0
    );
}

#[test]
fn u418b_a_failed_save_or_copy_writes_nothing() {
    let (_app, window) = test_window();
    assert_eq!(
        invoke(
            &window,
            "gpu_terminal_attach",
            json!({
                "terminalId": "x1",
                "rect": { "x": 0.0, "y": 0.0, "width": 800.0, "height": 500.0 },
                "dpr": 2.0
            })
        ),
        Ok(Value::Null)
    );
    let inputs: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
    {
        let sink = Arc::clone(&inputs);
        window.listen(EVENT_INPUT, move |ev| {
            if let Ok(v) = serde_json::from_str::<Value>(ev.payload())
                && let Ok(bytes) = serde_json::from_value::<Vec<u8>>(v["bytes"].clone())
            {
                sink.lock().unpoisoned().push(bytes);
            }
        });
    }
    let folder = tempfile::tempdir().expect("temp folder");
    let missing = folder.path().join("Missing.png");
    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, b"notes").expect("notes written");
    let state = window.state::<GpuTerminalState>();
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "x1",
        SurfaceInputEvent::PasteImage {
            png: vec![0; crate::paste::LIMIT + 1],
        },
    );
    assert!(inputs.lock().unpoisoned().is_empty());
    dispatch_surface_input(
        &window,
        state.manager(),
        state.renders(),
        state.scrolls(),
        "x1",
        SurfaceInputEvent::PasteFiles {
            paths: vec![missing.display().to_string(), notes.display().to_string()],
        },
    );
    let inputs = inputs.lock().unpoisoned();
    assert_eq!(
        inputs.len(),
        1,
        "only the readable path pastes, got {inputs:?}"
    );
    let text = String::from_utf8_lossy(&inputs[0]).into_owned();
    assert!(
        text.contains("notes.txt") && !text.contains("Missing.png"),
        "{text:?}"
    );
    assert_eq!(
        pasted_files_matching(|bytes| bytes.len() > crate::paste::LIMIT || bytes == b"notes"),
        0
    );
}
