//! AppKit surface input translation: maps native key/pointer/scroll/IME events onto
//! `gpu-terminal-engine` sessions and emits the resulting `gpu-terminal:*` events.

use std::sync::Arc;

use gpu_terminal_engine::keys;
use gpu_terminal_engine::{
    EditingKey, EngineError, Key, KeyAction, MacKeyEvent, Mods, MouseAction, MouseButton,
    TerminalEngineEvent,
};
use native::gpu_surface::{
    InputSink, KeyEvent as NativeKeyEvent, KeyModifiers, PointerButton, PointerEvent, PointerKind,
    ScrollEvent, SurfaceInputEvent,
};
use tauri::{Emitter, Runtime, WebviewWindow};

use crate::Unpoisoned;

use gpu_terminal_engine::{GpuTerminalManager, GpuTerminalSession};

use super::events::{EVENT_INPUT, InputEventPayload, emit_engine_events};
use super::render::RenderCoalescer;
use super::state::{capture_snapshot, engine_failure};

fn modifiers_to_ghostty_mods(mods: KeyModifiers) -> Mods {
    let mut out: Mods = 0;
    if mods.shift {
        out |= keys::GHOSTTY_MODS_SHIFT;
    }
    if mods.control {
        out |= keys::GHOSTTY_MODS_CTRL;
    }
    if mods.option {
        out |= keys::GHOSTTY_MODS_ALT;
    }
    if mods.command {
        out |= keys::GHOSTTY_MODS_SUPER;
    }
    if mods.caps_lock {
        out |= keys::GHOSTTY_MODS_CAPS_LOCK;
    }
    out
}

/// Map macOS Carbon/AppKit virtual key codes (`kVK_*`) to `libghostty-vt` physical `Key` codes.
fn macos_keycode_to_key(code: u16) -> Key {
    match code {
        0 => keys::GHOSTTY_KEY_A,
        1 => keys::GHOSTTY_KEY_S,
        2 => keys::GHOSTTY_KEY_D,
        3 => keys::GHOSTTY_KEY_F,
        4 => keys::GHOSTTY_KEY_H,
        5 => keys::GHOSTTY_KEY_G,
        6 => keys::GHOSTTY_KEY_Z,
        7 => keys::GHOSTTY_KEY_X,
        8 => keys::GHOSTTY_KEY_C,
        9 => keys::GHOSTTY_KEY_V,
        11 => keys::GHOSTTY_KEY_B,
        12 => keys::GHOSTTY_KEY_Q,
        13 => keys::GHOSTTY_KEY_W,
        14 => keys::GHOSTTY_KEY_E,
        15 => keys::GHOSTTY_KEY_R,
        16 => keys::GHOSTTY_KEY_Y,
        17 => keys::GHOSTTY_KEY_T,
        18 => keys::GHOSTTY_KEY_DIGIT_1,
        19 => keys::GHOSTTY_KEY_DIGIT_2,
        20 => keys::GHOSTTY_KEY_DIGIT_3,
        21 => keys::GHOSTTY_KEY_DIGIT_4,
        22 => keys::GHOSTTY_KEY_DIGIT_6,
        23 => keys::GHOSTTY_KEY_DIGIT_5,
        24 => keys::GHOSTTY_KEY_EQUAL,
        25 => keys::GHOSTTY_KEY_DIGIT_9,
        26 => keys::GHOSTTY_KEY_DIGIT_7,
        27 => keys::GHOSTTY_KEY_MINUS,
        28 => keys::GHOSTTY_KEY_DIGIT_8,
        29 => keys::GHOSTTY_KEY_DIGIT_0,
        30 => keys::GHOSTTY_KEY_BRACKET_RIGHT,
        31 => keys::GHOSTTY_KEY_O,
        32 => keys::GHOSTTY_KEY_U,
        33 => keys::GHOSTTY_KEY_BRACKET_LEFT,
        34 => keys::GHOSTTY_KEY_I,
        35 => keys::GHOSTTY_KEY_P,
        36 => keys::GHOSTTY_KEY_ENTER,
        37 => keys::GHOSTTY_KEY_L,
        38 => keys::GHOSTTY_KEY_J,
        39 => keys::GHOSTTY_KEY_QUOTE,
        40 => keys::GHOSTTY_KEY_K,
        41 => keys::GHOSTTY_KEY_SEMICOLON,
        42 => keys::GHOSTTY_KEY_BACKSLASH,
        43 => keys::GHOSTTY_KEY_COMMA,
        44 => keys::GHOSTTY_KEY_SLASH,
        45 => keys::GHOSTTY_KEY_N,
        46 => keys::GHOSTTY_KEY_M,
        47 => keys::GHOSTTY_KEY_PERIOD,
        48 => keys::GHOSTTY_KEY_TAB,
        49 => keys::GHOSTTY_KEY_SPACE,
        50 => keys::GHOSTTY_KEY_BACKQUOTE,
        51 => keys::GHOSTTY_KEY_BACKSPACE,
        53 => keys::GHOSTTY_KEY_ESCAPE,
        65 => keys::GHOSTTY_KEY_NUMPAD_DECIMAL,
        67 => keys::GHOSTTY_KEY_NUMPAD_MULTIPLY,
        69 => keys::GHOSTTY_KEY_NUMPAD_ADD,
        71 => keys::GHOSTTY_KEY_NUMPAD_CLEAR,
        75 => keys::GHOSTTY_KEY_NUMPAD_DIVIDE,
        76 => keys::GHOSTTY_KEY_NUMPAD_ENTER,
        78 => keys::GHOSTTY_KEY_NUMPAD_SUBTRACT,
        79 => keys::GHOSTTY_KEY_F18,
        80 => keys::GHOSTTY_KEY_F19,
        81 => keys::GHOSTTY_KEY_NUMPAD_EQUAL,
        82 => keys::GHOSTTY_KEY_NUMPAD_0,
        83 => keys::GHOSTTY_KEY_NUMPAD_1,
        84 => keys::GHOSTTY_KEY_NUMPAD_2,
        85 => keys::GHOSTTY_KEY_NUMPAD_3,
        86 => keys::GHOSTTY_KEY_NUMPAD_4,
        87 => keys::GHOSTTY_KEY_NUMPAD_5,
        88 => keys::GHOSTTY_KEY_NUMPAD_6,
        89 => keys::GHOSTTY_KEY_NUMPAD_7,
        90 => keys::GHOSTTY_KEY_F20,
        91 => keys::GHOSTTY_KEY_NUMPAD_8,
        92 => keys::GHOSTTY_KEY_NUMPAD_9,
        96 => keys::GHOSTTY_KEY_F5,
        97 => keys::GHOSTTY_KEY_F6,
        98 => keys::GHOSTTY_KEY_F7,
        99 => keys::GHOSTTY_KEY_F3,
        100 => keys::GHOSTTY_KEY_F8,
        101 => keys::GHOSTTY_KEY_F9,
        103 => keys::GHOSTTY_KEY_F11,
        105 => keys::GHOSTTY_KEY_F13,
        106 => keys::GHOSTTY_KEY_F16,
        107 => keys::GHOSTTY_KEY_F14,
        109 => keys::GHOSTTY_KEY_F10,
        111 => keys::GHOSTTY_KEY_F12,
        113 => keys::GHOSTTY_KEY_F15,
        114 => keys::GHOSTTY_KEY_INSERT,
        115 => keys::GHOSTTY_KEY_HOME,
        116 => keys::GHOSTTY_KEY_PAGE_UP,
        117 => keys::GHOSTTY_KEY_DELETE,
        118 => keys::GHOSTTY_KEY_F4,
        119 => keys::GHOSTTY_KEY_END,
        120 => keys::GHOSTTY_KEY_F2,
        121 => keys::GHOSTTY_KEY_PAGE_DOWN,
        122 => keys::GHOSTTY_KEY_F1,
        123 => keys::GHOSTTY_KEY_ARROW_LEFT,
        124 => keys::GHOSTTY_KEY_ARROW_RIGHT,
        125 => keys::GHOSTTY_KEY_ARROW_DOWN,
        126 => keys::GHOSTTY_KEY_ARROW_UP,
        _ => keys::GHOSTTY_KEY_UNIDENTIFIED,
    }
}

fn editing_key_for_macos_keycode(code: u16) -> Option<EditingKey> {
    match code {
        36 | 76 => Some(EditingKey::Enter),
        51 => Some(EditingKey::Backspace),
        123 => Some(EditingKey::ArrowLeft),
        124 => Some(EditingKey::ArrowRight),
        _ => None,
    }
}

/// Filter out C0 control characters (`U+0000..=U+001F`, `U+007F`) and macOS function-key PUA
/// scalars (`U+F700..=U+F8FF`), as required by `ghostty_key_event_set_utf8`.
fn filter_key_text(raw: Option<&str>) -> Option<&str> {
    let text = raw?;
    let first = text.chars().next()?;
    let cp = u32::from(first);
    if cp < 0x20 || cp == 0x7F || (0xF700..=0xF8FF).contains(&cp) {
        return None;
    }
    Some(text)
}

fn handle_native_key_down(
    session: &mut GpuTerminalSession,
    ev: &NativeKeyEvent,
) -> Result<Vec<TerminalEngineEvent>, EngineError> {
    // 1. macOS editing keys (U2242: Cmd/Opt + Backspace/Left/Right) & Shift+Enter (U399).
    if let Some(editing_key) = editing_key_for_macos_keycode(ev.key_code) {
        let mac_events = session.handle_mac_key(MacKeyEvent {
            key: editing_key,
            ctrl: ev.modifiers.control,
            alt: ev.modifiers.option,
            shift: ev.modifiers.shift,
            meta: ev.modifiers.command,
            composing: false,
        });
        if !mac_events.is_empty() {
            return Ok(mac_events);
        }
    }

    // Option is Alt, not an accent. The encoder ignores Alt when text is present and drops a
    // printable Alt key without it, so the Meta prefix goes as ESC + the unmodified character.
    if ev.modifiers.option
        && !ev.modifiers.command
        && !ev.modifiers.control
        && let Some(text) = filter_key_text(ev.characters_ignoring_modifiers.as_deref())
    {
        let mut bytes = vec![0x1b];
        bytes.extend_from_slice(text.as_bytes());
        return Ok(session.send_user_input(bytes));
    }

    // 2. Physical key encoding via `libghostty-vt`'s `KeyEncoder`.
    let action = if ev.is_repeat {
        KeyAction::Repeat
    } else {
        KeyAction::Press
    };
    let key = macos_keycode_to_key(ev.key_code);
    let mods = modifiers_to_ghostty_mods(ev.modifiers);
    let text = filter_key_text(ev.committed_text.as_deref())
        .or_else(|| filter_key_text(ev.characters.as_deref()));
    let unshifted_cp = filter_key_text(ev.characters_ignoring_modifiers.as_deref())
        .and_then(|s| s.chars().next())
        .map(u32::from);

    session.handle_key_event(action, key, mods, text, unshifted_cp)
}

fn handle_native_key_up(
    session: &mut GpuTerminalSession,
    ev: &NativeKeyEvent,
) -> Result<Vec<TerminalEngineEvent>, EngineError> {
    let key = macos_keycode_to_key(ev.key_code);
    let mods = modifiers_to_ghostty_mods(ev.modifiers);
    let unshifted_cp = filter_key_text(ev.characters_ignoring_modifiers.as_deref())
        .and_then(|s| s.chars().next())
        .map(u32::from);
    session.handle_key_event(KeyAction::Release, key, mods, None, unshifted_cp)
}

fn handle_native_pointer(
    session: &mut GpuTerminalSession,
    ptr: &PointerEvent,
) -> Result<Vec<TerminalEngineEvent>, EngineError> {
    let dpr = f64::from(session.cell_metrics().dpr).max(1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x_px = (ptr.x * dpr) as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y_px = (ptr.y * dpr) as f32;
    let action = match ptr.kind {
        PointerKind::Down => MouseAction::Press,
        PointerKind::Up => MouseAction::Release,
        PointerKind::Dragged | PointerKind::Moved => MouseAction::Motion,
    };
    let button = match ptr.kind {
        PointerKind::Moved => None,
        _ => match ptr.button {
            PointerButton::Left => Some(MouseButton::Left),
            PointerButton::Right => Some(MouseButton::Right),
            PointerButton::Middle => Some(MouseButton::Middle),
            PointerButton::Other(3) => Some(MouseButton::Four),
            PointerButton::Other(4) => Some(MouseButton::Five),
            PointerButton::Other(_) => None,
        },
    };
    let mods = modifiers_to_ghostty_mods(ptr.modifiers);
    let mut events = session.handle_mouse_event(action, button, mods, x_px, y_px)?;
    // Selection follows the same pointer when the program is not tracking the mouse; a drag
    // extends from the press anchor, so a hover move changes nothing.
    let selection = match ptr.kind {
        PointerKind::Down => session.begin_selection(x_px, y_px, ptr.click_count),
        PointerKind::Dragged | PointerKind::Moved => session.extend_selection(x_px, y_px),
        PointerKind::Up => session.end_selection(),
    };
    events.extend(selection);
    Ok(events)
}

fn handle_native_scroll(
    session: &mut GpuTerminalSession,
    scroll: &ScrollEvent,
) -> Result<(Vec<TerminalEngineEvent>, bool), EngineError> {
    if scroll.delta_y.abs() < f64::EPSILON {
        return Ok((Vec::new(), false));
    }

    let metrics = session.cell_metrics();
    let dpr = f64::from(metrics.dpr).max(1.0);
    if session.is_mouse_tracking() {
        let button = if scroll.delta_y > 0.0 {
            MouseButton::Four
        } else {
            MouseButton::Five
        };
        let mods = modifiers_to_ghostty_mods(scroll.modifiers);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let events = session.handle_mouse_event(
            MouseAction::Press,
            Some(button),
            mods,
            (scroll.x * dpr) as f32,
            (scroll.y * dpr) as f32,
        )?;
        return Ok((events, false));
    }

    // AppKit positive scrollingDeltaY scrolls up into history; GhosttyBackend uses negative delta
    // to scroll up into history and positive to scroll down toward bottom.
    let raw_lines = if scroll.has_precise_scrolling_deltas {
        let cell_h_css = (f64::from(metrics.cell_height_px) / dpr).max(1.0);
        scroll.delta_y / cell_h_css
    } else {
        scroll.delta_y * 3.0
    };
    #[allow(clippy::cast_possible_truncation)]
    let magnitude = raw_lines.abs().round().max(1.0) as i32;
    let delta_lines = if scroll.delta_y > 0.0 {
        -magnitude
    } else {
        magnitude
    };

    let events = session.scroll(delta_lines);
    Ok((events, true))
}

pub(super) fn dispatch_surface_input<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    terminal_id: &str,
    event: SurfaceInputEvent,
) {
    match event {
        SurfaceInputEvent::TextCommit { text } => {
            if text.is_empty() {
                return;
            }
            if let Err(error) = window.emit(
                EVENT_INPUT,
                InputEventPayload {
                    terminal_id: terminal_id.to_owned(),
                    bytes: text.into_bytes(),
                    user_input: true,
                },
            ) {
                crate::diagnostics::failure("emit gpu-terminal text commit", &error);
            }
        }
        SurfaceInputEvent::FocusChanged { focused } => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let (events, snapshot) = {
                let mut session = handle.lock().unpoisoned();
                let mut events = session.set_focus(focused);
                if !events
                    .iter()
                    .any(|e| matches!(e, TerminalEngineEvent::Focus(_)))
                {
                    events.push(TerminalEngineEvent::Focus(focused));
                }
                let snapshot = capture_snapshot(&session);
                (events, snapshot)
            };
            emit_engine_events(window, terminal_id, events, &snapshot);
            super::render::schedule_render(window, manager, renders, terminal_id);
        }
        SurfaceInputEvent::KeyDown(key_ev) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.lock().unpoisoned();
                handle_native_key_down(&mut session, &key_ev)
                    .map(|events| (events, capture_snapshot(&session)))
            };
            match result {
                Ok((events, snapshot)) => {
                    emit_engine_events(window, terminal_id, events, &snapshot);
                }
                Err(error) => engine_failure("encode gpu-terminal keyDown", &error),
            }
        }
        SurfaceInputEvent::KeyUp(key_ev) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.lock().unpoisoned();
                handle_native_key_up(&mut session, &key_ev)
                    .map(|events| (events, capture_snapshot(&session)))
            };
            match result {
                Ok((events, snapshot)) => {
                    emit_engine_events(window, terminal_id, events, &snapshot);
                }
                Err(error) => engine_failure("encode gpu-terminal keyUp", &error),
            }
        }
        SurfaceInputEvent::Pointer(ptr) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.lock().unpoisoned();
                handle_native_pointer(&mut session, &ptr)
                    .map(|events| (events, capture_snapshot(&session)))
            };
            match result {
                Ok((events, snapshot)) => {
                    emit_engine_events(window, terminal_id, events, &snapshot);
                    // A selection painted from the pointer changes the frame even when the
                    // terminal raised no VT event.
                    super::render::schedule_render(window, manager, renders, terminal_id);
                }
                Err(error) => engine_failure("handle gpu-terminal pointer", &error),
            }
        }
        SurfaceInputEvent::Scroll(scroll) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.lock().unpoisoned();
                handle_native_scroll(&mut session, &scroll).map(|(events, needs_render)| {
                    (events, needs_render, capture_snapshot(&session))
                })
            };
            match result {
                Ok((events, needs_render, snapshot)) => {
                    emit_engine_events(window, terminal_id, events, &snapshot);
                    if needs_render {
                        super::render::schedule_render(window, manager, renders, terminal_id);
                    }
                }
                Err(error) => engine_failure("handle gpu-terminal scroll", &error),
            }
        }
        SurfaceInputEvent::Copy => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let selection = handle.lock().unpoisoned().selection();
            if !selection.is_empty() {
                native::gpu_surface::copy_to_clipboard(&selection);
            }
        }
        SurfaceInputEvent::Paste { text } => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.lock().unpoisoned();
                session
                    .paste(&text)
                    .map(|events| (events, capture_snapshot(&session)))
            };
            match result {
                Ok((events, snapshot)) => emit_engine_events(window, terminal_id, events, &snapshot),
                Err(error) => engine_failure("paste into gpu-terminal", &error),
            }
        }
        SurfaceInputEvent::ImePreedit(_)
        | SurfaceInputEvent::ModifiersChanged(_)
        | SurfaceInputEvent::Pinch(_)
        | SurfaceInputEvent::AppChord(_) => {}
    }
}

pub(super) fn make_input_sink<R: Runtime>(
    window: WebviewWindow<R>,
    manager: Arc<GpuTerminalManager>,
    renders: Arc<RenderCoalescer>,
    terminal_id: String,
) -> InputSink {
    Arc::new(move |event| {
        dispatch_surface_input(&window, &manager, &renders, &terminal_id, event);
    })
}
