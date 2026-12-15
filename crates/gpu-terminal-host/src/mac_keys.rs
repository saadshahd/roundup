//! U2242 and U399: the macOS editing keys and `⇧⏎`, ported from `emulator.ts`. The bytes are the
//! defaults of `ghostty +list-keybinds --default` on macOS plus xterm's own `⌥⌫` encoding; every
//! other chord keeps the engine's own encoding.

/// The keys this translator claims.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditingKey {
    Backspace,
    ArrowLeft,
    ArrowRight,
    Enter,
}

/// One keydown, as the platform reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: EditingKey,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    /// IME composition: the composition owns the key.
    pub composing: bool,
}

/// The bytes a keydown sends, or `None` when the engine's own encoding applies. Only a bare `⇧⏎`
/// and a bare `⌘` or `⌥` with ⌫, ← or → map; the handler claims a mapped key once, so the
/// engine never also encodes it.
pub fn key_bytes(event: KeyEvent) -> Option<&'static str> {
    if event.composing {
        return None;
    }

    // U399: a bare `⇧⏎` sends the bytes `⌥⏎` sends, which Claude Code reads as a new line.
    if event.key == EditingKey::Enter && event.shift && !event.alt && !event.ctrl && !event.meta {
        return Some("\x1b\r");
    }

    // U2242: exactly one of `⌘` or `⌥`, no `⌃` or `⇧`.
    if event.ctrl || event.shift || event.meta == event.alt {
        return None;
    }

    match event.key {
        EditingKey::Backspace if event.meta => Some("\x15"),
        EditingKey::Backspace => Some("\x1b\x7f"),
        EditingKey::ArrowLeft if event.meta => Some("\x01"),
        EditingKey::ArrowLeft => Some("\x1bb"),
        EditingKey::ArrowRight if event.meta => Some("\x05"),
        EditingKey::ArrowRight => Some("\x1bf"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BARE: KeyEvent = KeyEvent {
        key: EditingKey::Backspace,
        ctrl: false,
        alt: false,
        shift: false,
        meta: false,
        composing: false,
    };

    fn key(key: EditingKey, alt: bool, ctrl: bool, meta: bool, shift: bool) -> KeyEvent {
        KeyEvent {
            key,
            alt,
            ctrl,
            meta,
            shift,
            composing: false,
        }
    }

    #[test]
    fn u2242_cmd_backspace_left_right_write_line_start_and_end_bytes() {
        assert_eq!(
            key_bytes(key(EditingKey::Backspace, false, false, true, false)),
            Some("\x15")
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowLeft, false, false, true, false)),
            Some("\x01")
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowRight, false, false, true, false)),
            Some("\x05")
        );
    }

    #[test]
    fn u2242_option_backspace_left_right_write_word_bytes() {
        assert_eq!(
            key_bytes(key(EditingKey::Backspace, true, false, false, false)),
            Some("\x1b\x7f")
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowLeft, true, false, false, false)),
            Some("\x1bb")
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowRight, true, false, false, false)),
            Some("\x1bf")
        );
    }

    #[test]
    fn u2242_other_chords_keep_the_engine_s_encoding() {
        // Unmodified keys, both modifiers at once, and `⌃` or `⇧` added.
        assert_eq!(key_bytes(BARE), None);
        assert_eq!(
            key_bytes(key(EditingKey::Backspace, true, false, true, false)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowLeft, false, true, true, false)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowLeft, true, false, false, true)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::ArrowRight, false, true, false, false)),
            None
        );
        // The engine's own keys stay its own.
        assert_eq!(
            key_bytes(key(EditingKey::Enter, false, false, false, false)),
            None
        );
    }

    #[test]
    fn u399_shift_enter_writes_escape_carriage_return_once() {
        assert_eq!(
            key_bytes(key(EditingKey::Enter, false, false, false, true)),
            Some("\x1b\r")
        );
        // The other chords send what they sent before.
        assert_eq!(
            key_bytes(key(EditingKey::Enter, true, false, false, true)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::Enter, false, true, false, true)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::Enter, false, false, true, true)),
            None
        );
        assert_eq!(
            key_bytes(key(EditingKey::Enter, false, false, false, false)),
            None
        );
    }

    #[test]
    fn u399_shift_enter_during_composition_writes_nothing() {
        let composing = KeyEvent {
            composing: true,
            ..key(EditingKey::Enter, false, false, false, true)
        };

        assert_eq!(key_bytes(composing), None);

        let composing_edit = KeyEvent {
            composing: true,
            ..key(EditingKey::Backspace, false, false, true, false)
        };

        assert_eq!(key_bytes(composing_edit), None);
    }
}
