use gpu_terminal_host::mac_keys::ReservedChord;
use objc2_app_kit::{NSEventModifierFlags, NSEventType, NSTextInputClient};

use super::super::super::SurfaceInputEvent;
use super::*;

pub(crate) fn gt4a_dead_key_marks_then_commits_the_accented_character_once() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let (host, _webview, events) = attach_recording_host(mtm, &window);

    let key = |code: u16, flags: NSEventModifierFlags, chars: &str, no_mods: &str| {
        take_with(&events, || {
            let ev = make_key_event(window.windowNumber(), flags, chars, no_mods, code);
            host.view.keyDown(&ev);
        })
    };

    let marked = key(14, NSEventModifierFlags::Option, "\u{b4}", "e");
    assert!(host.view.hasMarkedText());
    assert!(matches!(
        marked.as_slice(),
        [SurfaceInputEvent::ImePreedit(preedit)] if preedit.text == "\u{b4}"
    ));
    assert!(
        !marked
            .iter()
            .any(|ev| matches!(ev, SurfaceInputEvent::KeyDown(_)))
    );

    let after = key(14, NSEventModifierFlags::empty(), "e", "e");
    assert!(!host.view.hasMarkedText());
    assert_eq!(
        after
            .iter()
            .filter(|ev| matches!(ev, SurfaceInputEvent::TextCommit { text } if text == "\u{e9}"))
            .count(),
        1
    );
    assert!(
        !after
            .iter()
            .any(|ev| matches!(ev, SurfaceInputEvent::KeyDown(_)))
    );

    let opt_b = key(11, NSEventModifierFlags::Option, "\u{222b}", "b");
    assert!(matches!(
        opt_b.as_slice(),
        [SurfaceInputEvent::KeyDown(k)] if k.committed_text.as_deref() == Some("\u{222b}")
    ));

    let opt_left = key(123, NSEventModifierFlags::Option, "\u{f702}", "\u{f702}");
    assert!(matches!(
        opt_left.as_slice(),
        [SurfaceInputEvent::KeyDown(k)] if k.key_code == 123 && k.modifiers.option && k.committed_text.is_none()
    ));
}

pub(crate) fn gt4b_cmd_f_equals_and_zero_reach_the_webview_as_one_app_chord_each() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let (host, webview, events) = attach_recording_host(mtm, &window);

    for (code, key) in [(3_u16, "f"), (24, "="), (29, "0")] {
        let recorded = take_with(&events, || {
            let ev = make_key_event(
                window.windowNumber(),
                NSEventModifierFlags::Command,
                key,
                key,
                code,
            );
            assert!(host.view.performKeyEquivalent(&ev));
        });
        assert!(
            matches!(
                recorded.as_slice(),
                [SurfaceInputEvent::AppChord(chord)] if chord.key_code == code && chord.modifiers.command
            ),
            "Cmd+{key} is exactly one AppChord and no KeyDown"
        );
    }
    assert_eq!(webview.ivars().chords.get(), 0);
}

pub(crate) fn gt37_a_key_and_its_repeats_and_release_go_to_one_owner() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let (host, _webview, events) = attach_recording_host(mtm, &window);
    let option = NSEventModifierFlags::Option;
    let plain = NSEventModifierFlags::empty();
    let press = |code: u16, flags: NSEventModifierFlags, key: &str, repeat: bool| {
        take_with(&events, || {
            host.view.keyDown(&key_event(
                NSEventType::KeyDown,
                window.windowNumber(),
                flags,
                (key, key),
                repeat,
                code,
            ));
        })
    };
    let release = |code: u16, key: &str| {
        take_with(&events, || {
            host.view.keyUp(&key_event(
                NSEventType::KeyUp,
                window.windowNumber(),
                plain,
                (key, key),
                false,
                code,
            ));
        })
    };
    let to_app = |recorded: &[SurfaceInputEvent], repeat: bool| matches!(recorded, [SurfaceInputEvent::AppChord(key)] if key.is_repeat == repeat);
    let to_terminal =
        |recorded: &[SurfaceInputEvent]| matches!(recorded, [SurfaceInputEvent::KeyDown(_)]);

    host.set_reserved_keys(ReservedKeys {
        next_key: false,
        chords: vec![ReservedChord {
            key: "Slash".to_owned(),
            shift: false,
            control: false,
            option: true,
            command: false,
        }],
    });
    assert!(to_app(&press(44, option, "/", false), false));
    host.set_reserved_keys(ReservedKeys::default());
    assert!(to_app(&press(44, option, "/", true), true));
    assert!(release(44, "/").is_empty());
    assert!(to_terminal(&press(44, option, "/", false)));

    host.set_reserved_keys(ReservedKeys {
        next_key: true,
        chords: Vec::new(),
    });
    assert!(to_app(&press(11, plain, "b", false), false));
    assert!(to_app(&press(11, plain, "b", true), true));
    assert!(to_terminal(&press(45, plain, "n", false)));
    assert!(release(11, "b").is_empty());
    assert!(matches!(
        release(45, "n").as_slice(),
        [SurfaceInputEvent::KeyUp(_)]
    ));
}
