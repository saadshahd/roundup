use super::*;

fn press(
    backend: &mut GhosttyBackend,
    key: Key,
    mods: Mods,
    text: Option<&str>,
    cp: u32,
) -> Vec<u8> {
    backend.drain_events();
    backend
        .handle_key_event(KeyAction::Press, key, mods, text, Some(cp))
        .expect("key")
        .into_iter()
        .filter_map(|event| match event {
            TerminalEngineEvent::Input { bytes, .. } => Some(bytes),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn gn2_kitty_shift_letter_sends_shifted_text() {
    let mut backend = backend();
    backend.write(b"\x1b[>1u");
    let out = press(
        &mut backend,
        ghostty_vt::keys::GHOSTTY_KEY_A,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
        Some("A"),
        u32::from('A'),
    );
    assert_eq!(out, b"A");
}

#[test]
fn gn2_kitty_shift_digit_sends_shifted_text() {
    let mut backend = backend();
    backend.write(b"\x1b[>1u");
    let out = press(
        &mut backend,
        ghostty_vt::keys::GHOSTTY_KEY_DIGIT_1,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
        Some("!"),
        u32::from('!'),
    );
    assert_eq!(out, b"!");
}

#[test]
fn gn2_modify_other_keys_shift_letter_sends_shifted_text() {
    let mut backend = backend();
    backend.write(b"\x1b[>4;2m");
    let out = press(
        &mut backend,
        ghostty_vt::keys::GHOSTTY_KEY_A,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
        Some("A"),
        u32::from('A'),
    );
    assert_eq!(out, b"A");
}

#[test]
fn gn2_shift_ctrl_letter_keeps_shift_modifier() {
    let mut backend = backend();
    backend.write(b"\x1b[>1u");
    let out = press(
        &mut backend,
        ghostty_vt::keys::GHOSTTY_KEY_A,
        ghostty_vt::GHOSTTY_MODS_SHIFT | ghostty_vt::GHOSTTY_MODS_CTRL,
        None,
        u32::from('A'),
    );
    assert_eq!(out, b"\x1b[97;6u");
}

fn selected_text(backend: &mut GhosttyBackend) -> String {
    backend.selection()
}

fn select_fixture() -> (GhosttyBackend, f32, f32) {
    let mut backend = backend();
    backend.write(b"abcdefghij");
    let px = backend.padding_px[0] as f32;
    let py = backend.padding_px[1] as f32;
    (backend, px, py)
}

fn cell_x(backend: &GhosttyBackend, px: f32, col: usize) -> f32 {
    px + (col as f32 + 0.5) * backend.geometry.cell_width.max(1) as f32
}

#[test]
fn gn4_shift_click_extends_selection() {
    let (mut backend, px, py) = select_fixture();
    let y = py + 1.0;
    let x1 = cell_x(&backend, px, 1);
    backend.begin_selection(x1, y, 1, 0);
    backend.extend_selection(cell_x(&backend, px, 3), y);
    backend.end_selection();
    assert_eq!(selected_text(&mut backend), "bcd");
    backend.begin_selection(
        cell_x(&backend, px, 6),
        y,
        1,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
    );
    backend.end_selection();
    assert_eq!(selected_text(&mut backend), "bcdefg");
}

#[test]
fn gn4_plain_click_starts_new_selection() {
    let (mut backend, px, py) = select_fixture();
    let y = py + 1.0;
    backend.begin_selection(cell_x(&backend, px, 1), y, 1, 0);
    backend.extend_selection(cell_x(&backend, px, 3), y);
    backend.end_selection();
    backend.begin_selection(cell_x(&backend, px, 6), y, 1, 0);
    assert_eq!(selected_text(&mut backend), "");
    backend.begin_selection(
        cell_x(&backend, px, 6),
        y,
        1,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
    );
    assert_eq!(selected_text(&mut backend), "");
}

fn click_then_multi_click_then_shift_click(count: isize) -> String {
    let mut backend = backend();
    backend.write(b"ab cd ef gh");
    let px = backend.padding_px[0] as f32;
    let y = backend.padding_px[1] as f32 + 1.0;
    backend.begin_selection(cell_x(&backend, px, 9), y, 1, 0);
    backend.end_selection();
    backend.begin_selection(cell_x(&backend, px, 3), y, count, 0);
    backend.end_selection();
    backend.begin_selection(
        cell_x(&backend, px, 6),
        y,
        1,
        ghostty_vt::GHOSTTY_MODS_SHIFT,
    );
    backend.end_selection();
    selected_text(&mut backend)
}

#[test]
fn gn5_shift_click_after_double_click_extends_from_word() {
    assert_eq!(click_then_multi_click_then_shift_click(2), "cd e");
}

#[test]
fn gn5_shift_click_after_triple_click_extends_from_line() {
    assert_eq!(click_then_multi_click_then_shift_click(3), "cd e");
}
