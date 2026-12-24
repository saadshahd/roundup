use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpu_terminal_engine::keys;
use gpu_terminal_engine::{
    EditingKey, EngineError, Key, KeyAction, MacKeyEvent, Mods, MouseAction, MouseButton,
    TerminalEngineEvent,
};
use native::gpu_surface::{
    KeyEvent as NativeKeyEvent, KeyModifiers, PointerButton, PointerEvent, PointerKind,
    ScrollEvent, SurfaceInputEvent,
};
use tauri::{Emitter, Runtime, WebviewWindow};

use crate::Unpoisoned;

use gpu_terminal_engine::{GpuTerminalManager, GpuTerminalSession};

use super::events::{
    AppChordEventPayload, EVENT_APP_CHORD, EVENT_INPUT, InputEventPayload, emit_engine_events,
};
use super::render::RenderCoalescer;
use super::state::{capture_snapshot, capture_snapshot_for_events, engine_failure};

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
        10 => keys::GHOSTTY_KEY_INTL_BACKSLASH,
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
        52 => keys::GHOSTTY_KEY_ENTER,
        53 => keys::GHOSTTY_KEY_ESCAPE,
        64 => keys::GHOSTTY_KEY_F17,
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
        36 | 52 | 76 => Some(EditingKey::Enter),
        51 => Some(EditingKey::Backspace),
        123 => Some(EditingKey::ArrowLeft),
        124 => Some(EditingKey::ArrowRight),
        _ => None,
    }
}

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

    let action = if ev.is_repeat {
        KeyAction::Repeat
    } else {
        KeyAction::Press
    };
    let key = macos_keycode_to_key(ev.key_code);
    let committed = filter_key_text(ev.committed_text.as_deref());
    let mut native_modifiers = ev.modifiers;
    if committed.is_some() {
        native_modifiers.option = false;
    }
    let mods = modifiers_to_ghostty_mods(native_modifiers);
    let text = committed.or_else(|| filter_key_text(ev.characters.as_deref()));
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
) -> Result<(Vec<TerminalEngineEvent>, bool), EngineError> {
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
    let selection_before = if session.is_mouse_tracking() {
        Some(session.selection())
    } else {
        None
    };
    let mut events =
        session.handle_mouse_event(action, button, mods, x_px, y_px, ptr.click_count)?;
    if let Some(before) = selection_before {
        let needs_render = session.selection() != before;
        return Ok((events, needs_render));
    }
    let (selection, needs_render) = if ptr.button == PointerButton::Left {
        match ptr.kind {
            PointerKind::Down => (
                session.begin_selection(x_px, y_px, ptr.click_count, mods),
                true,
            ),
            PointerKind::Dragged => (session.extend_selection(x_px, y_px), true),
            PointerKind::Up => (session.end_selection(), true),
            PointerKind::Moved => (Vec::new(), false),
        }
    } else {
        (Vec::new(), false)
    };
    events.extend(selection);
    Ok((events, needs_render))
}

const COARSE_WHEEL_LINES_PER_UNIT: f64 = 3.0;
const TRACKPAD_TICK_MAX_PX: f64 = 50.0;
const TRACKPAD_TICK_ROW_SCALE: f64 = 0.3;
const MAX_WHEEL_EVENTS_PER_SCROLL: u32 = 64;
const ACCUMULATOR_SNAP_EPSILON: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScrollDeltaUnit {
    Pixel,
    Line,
    Page,
    CoarseWheel,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ScrollInput {
    pub(super) delta_y: f64,
    pub(super) unit: ScrollDeltaUnit,
    pub(super) wheel_events: u32,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) modifiers: KeyModifiers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollOutcome {
    None,
    ViewportLines(i32),
    MouseWheelSteps { up: bool, count: usize },
}

#[derive(Clone, Copy, Debug, Default)]
struct ScrollAccumulator {
    remainder: f64,
    mouse_tracking: bool,
}

impl ScrollAccumulator {
    fn consume(
        &mut self,
        scroll: &ScrollInput,
        cell_h_css: f64,
        visible_rows: u16,
        mouse_tracking: bool,
    ) -> ScrollOutcome {
        let ScrollInput {
            delta_y,
            unit,
            wheel_events,
            ..
        } = *scroll;
        if !delta_y.is_finite() || delta_y.abs() < f64::EPSILON {
            return ScrollOutcome::None;
        }
        if self.mouse_tracking != mouse_tracking {
            self.remainder = 0.0;
            self.mouse_tracking = mouse_tracking;
        }
        if self.remainder * delta_y < 0.0 {
            self.remainder = 0.0;
        }
        if mouse_tracking {
            return self.consume_wheel_presses(delta_y, unit, wheel_events, cell_h_css);
        }

        let rows = match unit {
            ScrollDeltaUnit::Pixel => delta_y / cell_h_css.max(1.0),
            ScrollDeltaUnit::Line => delta_y,
            ScrollDeltaUnit::Page => delta_y * f64::from(visible_rows.max(1)),
            ScrollDeltaUnit::CoarseWheel => delta_y * COARSE_WHEEL_LINES_PER_UNIT,
        };
        let whole = self.take_whole_rows(rows);
        let clamped = (-whole).clamp(f64::from(i32::MIN + 1), f64::from(i32::MAX));
        #[allow(clippy::cast_possible_truncation)]
        let delta_lines = clamped as i32;
        if delta_lines == 0 {
            ScrollOutcome::None
        } else {
            ScrollOutcome::ViewportLines(delta_lines)
        }
    }

    fn consume_wheel_presses(
        &mut self,
        delta_y: f64,
        unit: ScrollDeltaUnit,
        wheel_events: u32,
        cell_h_css: f64,
    ) -> ScrollOutcome {
        let events = wheel_events.clamp(1, MAX_WHEEL_EVENTS_PER_SCROLL);
        let per_event = delta_y / f64::from(events);
        let rows = if unit == ScrollDeltaUnit::Pixel {
            let scale = if per_event.abs() < TRACKPAD_TICK_MAX_PX {
                TRACKPAD_TICK_ROW_SCALE
            } else {
                1.0
            };
            per_event / cell_h_css.max(1.0) * scale
        } else {
            per_event.signum()
        };
        let count = (0..events)
            .filter(|_| self.take_whole_rows(rows) != 0.0)
            .count();
        if count == 0 {
            ScrollOutcome::None
        } else {
            ScrollOutcome::MouseWheelSteps {
                up: delta_y > 0.0,
                count,
            }
        }
    }

    fn take_whole_rows(&mut self, rows: f64) -> f64 {
        let total = self.remainder + rows;
        let whole = (total + total.signum() * ACCUMULATOR_SNAP_EPSILON).trunc();
        let rem = total - whole;
        self.remainder = if rem.abs() <= ACCUMULATOR_SNAP_EPSILON {
            0.0
        } else {
            rem
        };
        whole
    }
}

#[derive(Default)]
pub(super) struct ScrollAccumulators {
    slots: Mutex<HashMap<String, ScrollAccumulator>>,
}

impl ScrollAccumulators {
    fn consume(
        &self,
        terminal_id: &str,
        scroll: &ScrollInput,
        cell_h_css: f64,
        visible_rows: u16,
        mouse_tracking: bool,
    ) -> ScrollOutcome {
        let mut slots = self.slots.lock().unpoisoned();
        let acc = slots.entry(terminal_id.to_owned()).or_default();
        acc.consume(scroll, cell_h_css, visible_rows, mouse_tracking)
    }

    pub(super) fn clear(&self, terminal_id: &str) {
        if let Some(acc) = self.slots.lock().unpoisoned().get_mut(terminal_id) {
            acc.remainder = 0.0;
        }
    }

    pub(super) fn drop_slot(&self, terminal_id: &str) {
        self.slots.lock().unpoisoned().remove(terminal_id);
    }
}

fn handle_scroll_input(
    session: &mut GpuTerminalSession,
    scrolls: &ScrollAccumulators,
    terminal_id: &str,
    scroll: &ScrollInput,
) -> Result<(Vec<TerminalEngineEvent>, bool), EngineError> {
    let metrics = session.cell_metrics();
    let dpr = f64::from(metrics.dpr).max(1.0);
    let cell_h_css = (f64::from(metrics.cell_height_px) / dpr).max(1.0);
    let visible_rows = session.size().rows;
    let mouse_tracking = session.is_mouse_tracking();

    match scrolls.consume(
        terminal_id,
        scroll,
        cell_h_css,
        visible_rows,
        mouse_tracking,
    ) {
        ScrollOutcome::None => Ok((Vec::new(), false)),
        ScrollOutcome::ViewportLines(delta_lines) => {
            let events = session.scroll(delta_lines);
            let moved = !events.is_empty();
            Ok((events, moved))
        }
        ScrollOutcome::MouseWheelSteps { up, count } => {
            let button = if up {
                MouseButton::Four
            } else {
                MouseButton::Five
            };
            let mods = modifiers_to_ghostty_mods(scroll.modifiers);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let x_px = (scroll.x * dpr) as f32;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let y_px = (scroll.y * dpr) as f32;
            let mut events = Vec::new();
            for _ in 0..count {
                events.extend(session.handle_mouse_event(
                    MouseAction::Press,
                    Some(button),
                    mods,
                    x_px,
                    y_px,
                    1,
                )?);
            }
            Ok((events, false))
        }
    }
}

pub(super) fn dispatch_scroll_input<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    scrolls: &Arc<ScrollAccumulators>,
    terminal_id: &str,
    scroll: &ScrollInput,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    let result = {
        let mut session = handle.session();
        handle_scroll_input(&mut session, scrolls, terminal_id, scroll).map(
            |(mut events, needs_render)| {
                if needs_render {
                    events.retain(|event| !matches!(event, TerminalEngineEvent::Frame));
                }
                let snapshot =
                    (!events.is_empty()).then(|| capture_snapshot_for_events(&session, &events));
                (events, needs_render, snapshot)
            },
        )
    };
    match result {
        Ok((events, needs_render, snapshot)) => {
            if let Some(snapshot) = snapshot {
                emit_engine_events(window, terminal_id, events, &snapshot);
            }
            if needs_render {
                super::render::schedule_render(window, manager, renders, terminal_id);
            }
        }
        Err(error) => engine_failure("handle gpu-terminal scroll", &error),
    }
}

fn scroll_input_from_native(scroll: &ScrollEvent) -> ScrollInput {
    ScrollInput {
        delta_y: scroll.delta_y,
        unit: if scroll.has_precise_scrolling_deltas {
            ScrollDeltaUnit::Pixel
        } else {
            ScrollDeltaUnit::CoarseWheel
        },
        wheel_events: 1,
        x: scroll.x,
        y: scroll.y,
        modifiers: scroll.modifiers,
    }
}

pub(super) fn dispatch_surface_input<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    renders: &Arc<RenderCoalescer>,
    scrolls: &Arc<ScrollAccumulators>,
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
            super::render::keep_cursor_lit(window, manager, renders, terminal_id);
        }
        SurfaceInputEvent::FocusChanged { focused } => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let (events, snapshot) = {
                let mut session = handle.session();
                session.set_focus(focused);
                let mut events = session.drain_events();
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
                let mut session = handle.session();
                handle_native_key_down(&mut session, &key_ev)
                    .map(|events| (events, capture_snapshot(&session)))
            };
            match result {
                Ok((events, snapshot)) => {
                    emit_engine_events(window, terminal_id, events, &snapshot);
                }
                Err(error) => engine_failure("encode gpu-terminal keyDown", &error),
            }
            super::render::keep_cursor_lit(window, manager, renders, terminal_id);
        }
        SurfaceInputEvent::KeyUp(key_ev) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let result = {
                let mut session = handle.session();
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
                let mut session = handle.session();
                handle_native_pointer(&mut session, &ptr).map(|(events, needs_render)| {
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
                Err(error) => engine_failure("handle gpu-terminal pointer", &error),
            }
        }
        SurfaceInputEvent::Scroll(scroll) => {
            let input = scroll_input_from_native(&scroll);
            dispatch_scroll_input(window, manager, renders, scrolls, terminal_id, &input);
        }
        SurfaceInputEvent::Copy => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            let selection = handle.session().selection();
            if !selection.is_empty() {
                native::gpu_surface::copy_to_clipboard(&selection);
            }
        }
        SurfaceInputEvent::Paste { text } => paste(window, manager, terminal_id, &text),
        SurfaceInputEvent::PasteImage { png } => {
            if manager.get(terminal_id).is_none() {
                return;
            }
            match crate::paste::save_in_cache("image/png", &png) {
                Ok(path) => paste(window, manager, terminal_id, &pasted_path(&path)),
                Err(error) => {
                    let _ = crate::diagnostics::report(
                        "save gpu-terminal pasted image",
                        &error.message,
                    );
                }
            }
        }
        SurfaceInputEvent::AppChord(key_ev) => {
            if let Some(payload) = app_chord_payload(terminal_id, &key_ev)
                && let Err(error) = window.emit(EVENT_APP_CHORD, payload)
            {
                crate::diagnostics::failure("emit gpu-terminal app chord", &error);
            }
        }
        SurfaceInputEvent::ImePreedit(preedit) => {
            let Some(handle) = manager.get(terminal_id) else {
                return;
            };
            handle.session().set_preedit(&preedit.text);
            super::render::schedule_render(window, manager, renders, terminal_id);
        }
        SurfaceInputEvent::PasteFiles { paths } => {
            if manager.get(terminal_id).is_none() {
                return;
            }
            let pasted: String = paths
                .iter()
                .filter_map(|path| pasted_file(std::path::Path::new(path)))
                .map(|path| pasted_path(&path))
                .collect();
            if !pasted.is_empty() {
                paste(window, manager, terminal_id, &pasted);
            }
        }
        SurfaceInputEvent::ModifiersChanged(_) | SurfaceInputEvent::Pinch(_) => {}
    }
}

fn paste<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    terminal_id: &str,
    text: &str,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    let result = {
        let mut session = handle.session();
        session
            .paste(text)
            .map(|events| (events, capture_snapshot(&session)))
    };
    match result {
        Ok((events, snapshot)) => emit_engine_events(window, terminal_id, events, &snapshot),
        Err(error) => engine_failure("paste into gpu-terminal", &error),
    }
}

fn pasted_file(path: &std::path::Path) -> Option<std::path::PathBuf> {
    if !crate::paste::is_image(path) {
        return Some(path.to_path_buf());
    }
    crate::paste::save_dropped_in_cache(path)
        .inspect_err(|error| {
            let _ = crate::diagnostics::report("copy gpu-terminal pasted file", &error.message);
        })
        .ok()
}

fn pasted_path(path: &std::path::Path) -> String {
    format!("'{}' ", path.display().to_string().replace('\'', "'\\''"))
}

fn app_chord_payload(terminal_id: &str, ev: &NativeKeyEvent) -> Option<AppChordEventPayload> {
    let (dom_key, dom_code) = macos_keycode_to_dom(ev.key_code);
    let raw_key = ev
        .characters_ignoring_modifiers
        .as_deref()
        .filter(|s| {
            !s.is_empty()
                && !s
                    .chars()
                    .any(|c| c.is_control() || ('\u{F700}'..='\u{F8FF}').contains(&c))
        })
        .or(dom_key)?;
    let key = if ev.modifiers.shift {
        raw_key.to_owned()
    } else {
        raw_key.to_lowercase()
    };
    Some(AppChordEventPayload {
        terminal_id: terminal_id.to_owned(),
        key,
        code: dom_code.unwrap_or_default().to_owned(),
        shift: ev.modifiers.shift,
        ctrl: ev.modifiers.control,
        alt: ev.modifiers.option,
        meta: ev.modifiers.command,
    })
}

fn macos_keycode_to_dom(code: u16) -> (Option<&'static str>, Option<&'static str>) {
    match code {
        0 => (Some("a"), Some("KeyA")),
        1 => (Some("s"), Some("KeyS")),
        2 => (Some("d"), Some("KeyD")),
        3 => (Some("f"), Some("KeyF")),
        4 => (Some("h"), Some("KeyH")),
        5 => (Some("g"), Some("KeyG")),
        6 => (Some("z"), Some("KeyZ")),
        7 => (Some("x"), Some("KeyX")),
        8 => (Some("c"), Some("KeyC")),
        9 => (Some("v"), Some("KeyV")),
        11 => (Some("b"), Some("KeyB")),
        12 => (Some("q"), Some("KeyQ")),
        13 => (Some("w"), Some("KeyW")),
        14 => (Some("e"), Some("KeyE")),
        15 => (Some("r"), Some("KeyR")),
        16 => (Some("y"), Some("KeyY")),
        17 => (Some("t"), Some("KeyT")),
        18 => (Some("1"), Some("Digit1")),
        19 => (Some("2"), Some("Digit2")),
        20 => (Some("3"), Some("Digit3")),
        21 => (Some("4"), Some("Digit4")),
        22 => (Some("6"), Some("Digit6")),
        23 => (Some("5"), Some("Digit5")),
        24 => (Some("="), Some("Equal")),
        25 => (Some("9"), Some("Digit9")),
        26 => (Some("7"), Some("Digit7")),
        27 => (Some("-"), Some("Minus")),
        28 => (Some("8"), Some("Digit8")),
        29 => (Some("0"), Some("Digit0")),
        30 => (Some("]"), Some("BracketRight")),
        31 => (Some("o"), Some("KeyO")),
        32 => (Some("u"), Some("KeyU")),
        33 => (Some("["), Some("BracketLeft")),
        34 => (Some("i"), Some("KeyI")),
        35 => (Some("p"), Some("KeyP")),
        36 | 52 => (Some("Enter"), Some("Enter")),
        37 => (Some("l"), Some("KeyL")),
        38 => (Some("j"), Some("KeyJ")),
        39 => (Some("'"), Some("Quote")),
        40 => (Some("k"), Some("KeyK")),
        41 => (Some(";"), Some("Semicolon")),
        42 => (Some("\\"), Some("Backslash")),
        43 => (Some(","), Some("Comma")),
        44 => (Some("/"), Some("Slash")),
        45 => (Some("n"), Some("KeyN")),
        46 => (Some("m"), Some("KeyM")),
        47 => (Some("."), Some("Period")),
        48 => (Some("Tab"), Some("Tab")),
        49 => (Some(" "), Some("Space")),
        50 => (Some("`"), Some("Backquote")),
        51 => (Some("Backspace"), Some("Backspace")),
        53 => (Some("Escape"), Some("Escape")),
        117 => (Some("Delete"), Some("Delete")),
        123 => (Some("ArrowLeft"), Some("ArrowLeft")),
        124 => (Some("ArrowRight"), Some("ArrowRight")),
        125 => (Some("ArrowDown"), Some("ArrowDown")),
        126 => (Some("ArrowUp"), Some("ArrowUp")),
        _ => (None, None),
    }
}

pub(super) fn dispatch_pointer_reset<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    terminal_id: &str,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    let (events, snapshot) = {
        let mut session = handle.session();
        let events = session.reset_pointer();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(window, terminal_id, events, &snapshot);
}

pub(super) fn dispatch_pointer_leave<R: Runtime>(
    window: &WebviewWindow<R>,
    manager: &Arc<GpuTerminalManager>,
    terminal_id: &str,
) {
    let Some(handle) = manager.get(terminal_id) else {
        return;
    };
    let (events, snapshot) = {
        let mut session = handle.session();
        let events = session.clear_hover();
        let snapshot = capture_snapshot(&session);
        (events, snapshot)
    };
    emit_engine_events(window, terminal_id, events, &snapshot);
}
