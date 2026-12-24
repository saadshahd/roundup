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

fn select_fixture() -> GhosttyBackend {
    let mut backend = backend();
    backend.write(b"abcdefghij");
    backend
}

fn pointer(backend: &mut GhosttyBackend, action: MouseAction, col: u32, clicks: isize, mods: Mods) {
    let x = backend.padding_px[0] as f32 + (col as f32 + 0.5) * backend.geometry.cell_width as f32;
    let y = backend.padding_px[1] as f32 + 1.0;
    let handled = backend.handle_mouse_event(action, Some(MouseButton::Left), mods, x, y, clicks);
    assert!(handled.is_ok());
}

fn click(backend: &mut GhosttyBackend, col: u32, clicks: isize, mods: Mods) {
    pointer(backend, MouseAction::Press, col, clicks, mods);
    pointer(backend, MouseAction::Release, col, clicks, mods);
}

fn drag(backend: &mut GhosttyBackend, from: u32, to: u32) {
    pointer(backend, MouseAction::Press, from, 1, 0);
    pointer(backend, MouseAction::Motion, to, 1, 0);
    pointer(backend, MouseAction::Release, to, 1, 0);
}

#[test]
fn gn4_shift_click_extends_selection() {
    let mut backend = select_fixture();
    drag(&mut backend, 1, 3);
    assert_eq!(backend.selection(), "bcd");
    click(&mut backend, 6, 1, ghostty_vt::GHOSTTY_MODS_SHIFT);
    assert_eq!(backend.selection(), "bcdefg");
}

#[test]
fn gn4_plain_click_starts_new_selection() {
    let mut backend = select_fixture();
    drag(&mut backend, 1, 3);
    click(&mut backend, 6, 1, 0);
    assert_eq!(backend.selection(), "");
    click(&mut backend, 6, 1, ghostty_vt::GHOSTTY_MODS_SHIFT);
    assert_eq!(backend.selection(), "");
}

fn click_then_multi_click_then_shift_click(count: isize) -> String {
    let mut backend = backend();
    backend.write(b"ab cd ef gh");
    click(&mut backend, 9, 1, 0);
    click(&mut backend, 3, count, 0);
    click(&mut backend, 6, 1, ghostty_vt::GHOSTTY_MODS_SHIFT);
    backend.selection()
}

#[test]
fn gn5_shift_click_after_double_click_extends_from_word() {
    assert_eq!(click_then_multi_click_then_shift_click(2), "cd e");
}

#[test]
fn gn5_shift_click_after_triple_click_extends_from_line() {
    assert_eq!(click_then_multi_click_then_shift_click(3), "cd e");
}
