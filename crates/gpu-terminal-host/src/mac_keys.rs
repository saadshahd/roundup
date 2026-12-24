use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditingKey {
    Backspace,
    ArrowLeft,
    ArrowRight,
    Enter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: EditingKey,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub meta: bool,
    pub composing: bool,
}

pub fn key_bytes(event: KeyEvent) -> Option<&'static str> {
    if event.composing {
        return None;
    }

    if event.key == EditingKey::Enter && event.shift && !event.alt && !event.ctrl && !event.meta {
        return Some("\x1b\r");
    }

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReservedChord {
    pub key: String,
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReservedKeys {
    pub next_key: bool,
    pub chords: Vec<ReservedChord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press<'a> {
    pub code: Option<&'a str>,
    pub key: Option<&'a str>,
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOwner {
    App,
    MenuThenApp,
    Terminal,
}

impl ReservedChord {
    fn matches(&self, press: Press<'_>) -> bool {
        self.shift == press.shift
            && self.control == press.control
            && self.option == press.option
            && self.command == press.command
            && (press.code == Some(self.key.as_str())
                || press
                    .key
                    .is_some_and(|key| self.key.eq_ignore_ascii_case(key)))
    }
}

impl ReservedKeys {
    pub fn owner(&self, press: Press<'_>) -> KeyOwner {
        if self.next_key || self.chords.iter().any(|chord| chord.matches(press)) {
            return KeyOwner::App;
        }
        let edits_line = !(press.control || press.option || press.shift)
            && matches!(
                press.code,
                Some("Backspace" | "Delete" | "ArrowLeft" | "ArrowRight")
            );
        if press.command && !edits_line {
            KeyOwner::MenuThenApp
        } else {
            KeyOwner::Terminal
        }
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

    const PLAIN: Press<'static> = Press {
        code: Some("KeyC"),
        key: Some("c"),
        shift: false,
        control: false,
        option: false,
        command: false,
    };

    #[test]
    fn gt37_every_catalogued_shortcut_goes_to_the_app() -> Result<(), serde_json::Error> {
        let chords: Vec<ReservedChord> = serde_json::from_str(include_str!(
            "../../../apps/desktop/src/keys/reservedKeys.json"
        ))?;
        let reserved = ReservedKeys {
            next_key: false,
            chords: chords.clone(),
        };

        assert!(!chords.is_empty());
        for chord in &chords {
            let press = Press {
                code: Some(&chord.key),
                key: None,
                shift: chord.shift,
                control: chord.control,
                option: chord.option,
                command: chord.command,
            };
            assert_eq!(reserved.owner(press), KeyOwner::App, "{chord:?}");
        }
        assert_eq!(reserved.owner(PLAIN), KeyOwner::Terminal);
        Ok(())
    }

    #[test]
    fn gt37_an_unreserved_key_is_the_terminals_unless_it_holds_cmd() {
        let none = ReservedKeys::default();
        let command = Press {
            command: true,
            ..PLAIN
        };

        for (press, owner) in [
            (PLAIN, KeyOwner::Terminal),
            (
                Press {
                    control: true,
                    ..PLAIN
                },
                KeyOwner::Terminal,
            ),
            (
                Press {
                    option: true,
                    ..PLAIN
                },
                KeyOwner::Terminal,
            ),
            (command, KeyOwner::MenuThenApp),
            (
                Press {
                    code: Some("Backspace"),
                    ..command
                },
                KeyOwner::Terminal,
            ),
            (
                Press {
                    code: Some("Backspace"),
                    shift: true,
                    ..command
                },
                KeyOwner::MenuThenApp,
            ),
        ] {
            assert_eq!(none.owner(press), owner, "{press:?}");
        }
    }

    #[test]
    fn gt37_a_reserved_key_matches_as_printed_and_the_next_key_is_the_apps() {
        let zoom = ReservedChord {
            key: "=".to_owned(),
            shift: true,
            control: false,
            option: false,
            command: true,
        };
        let german_equal = Press {
            code: Some("Digit0"),
            key: Some("="),
            shift: true,
            command: true,
            ..PLAIN
        };

        assert_eq!(
            ReservedKeys {
                next_key: false,
                chords: vec![zoom]
            }
            .owner(german_equal),
            KeyOwner::App
        );
        assert_eq!(
            ReservedKeys {
                next_key: true,
                chords: Vec::new()
            }
            .owner(PLAIN),
            KeyOwner::App
        );
    }
}
