//! U8894a, U8894b: every shell command that does file or process work runs off the main thread,
//! and a command left on it is named, with its reason.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Each `#[tauri::command]` in `dir`'s `.rs` files, by function name, with whether it runs off the main thread.
fn commands(dir: &Path, found: &mut BTreeMap<String, bool>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            commands(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            let mut lines = source.lines();
            while let Some(line) = lines.next() {
                let attribute = line.trim();
                if attribute != "#[tauri::command]" && attribute != "#[tauri::command(async)]" {
                    continue;
                }
                let attribute_async = attribute.contains("(async)");
                for next in lines.by_ref() {
                    let next = next.trim();
                    if next.starts_with("#[") || next.starts_with("//") {
                        continue;
                    }
                    let signature = next
                        .strip_prefix("pub(crate) ")
                        .or_else(|| next.strip_prefix("pub "))
                        .unwrap_or(next);
                    let (is_async, rest) = match signature.strip_prefix("async fn ") {
                        Some(rest) => (true, rest),
                        None => (false, signature.strip_prefix("fn ").unwrap()),
                    };
                    let name = rest.split(['<', '(']).next().unwrap().to_owned();
                    found.insert(name, is_async || attribute_async);
                    break;
                }
            }
        }
    }
}

fn scan() -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    commands(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    found
}

/// Commands that stay plain `fn`, each with why it needs the main thread or touches memory alone.
const ALLOWED: &[(&str, &str)] = &[
    ("native_material", "AppKit window state"),
    ("set_window_title", "AppKit window call"),
    ("drag_window", "AppKit window call"),
    ("zoom_window", "AppKit window call"),
    ("set_menu_bar", "AppKit menu call"),
    ("select_project_menu", "AppKit menu call"),
    ("native_open", "swaps a channel in memory under a lock"),
    ("record_idle_evidence", "records evidence in memory"),
    ("fork_colour", "reads the Fork's colour from memory"),
    (
        "terminal_output_stop",
        "sends one message to a running task",
    ),
    (
        "terminal_output_consumed",
        "sends one message to a running task",
    ),
    (
        "gpu_terminal_attach",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_set_rect",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_detach",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_write",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_resize",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_set_theme",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_set_font",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_focus",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_mouse",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_scroll",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_scroll_to_bottom",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_find",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_selection",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_serialize",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_turns",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_select_turn",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_play_lines",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_reset",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_set_pictures",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_paste",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_scroll_place",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
    (
        "gpu_terminal_restore_scroll",
        "drives the in-memory GPU terminal engine or its native surface",
    ),
];

#[test]
fn u8894a_file_and_process_commands_are_async() {
    let found = scan();
    for name in [
        "feedback_facts",
        "close_project",
        "recent_projects",
        "projects",
        "canonical_project_path",
        "rename_project",
        "save_pasted_image",
        "save_dropped_image",
    ] {
        assert_eq!(
            found.get(name),
            Some(&true),
            "{name} runs on the main thread"
        );
    }
}

#[test]
fn u8894b_sync_commands_are_allow_listed() {
    for (name, is_async) in scan() {
        if !is_async {
            assert!(
                ALLOWED.iter().any(|(allowed, _)| *allowed == name),
                "{name} runs on the main thread and is not allow-listed"
            );
        }
    }
}
