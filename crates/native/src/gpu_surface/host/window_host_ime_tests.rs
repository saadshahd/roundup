use objc2_app_kit::NSTextInputClient;
use objc2_foundation::{NSAttributedString, NSRange, NSString};

use super::super::super::SurfaceInputEvent;
use super::super::super::ime_view::NOT_FOUND;
use super::*;

pub(crate) fn gt4d_pinyin_marked_text_streams_as_preedit_and_commit_clears_it() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let (host, _webview, events) = attach_recording_host(mtm, &window);

    let marked = take_with(&events, || {
        let text = NSAttributedString::initWithString(
            NSAttributedString::alloc(),
            &NSString::from_str("ni hao"),
        );
        // SAFETY: `text` is a live NSAttributedString passed to NSTextInputClient on the main thread.
        unsafe {
            host.view.setMarkedText_selectedRange_replacementRange(
                &text,
                NSRange::new(6, 0),
                NSRange::new(NOT_FOUND, 0),
            );
        }
    });
    assert!(host.view.hasMarkedText());
    assert!(matches!(
        marked.as_slice(),
        [SurfaceInputEvent::ImePreedit(preedit)] if preedit.text == "ni hao"
    ));

    let committed = take_with(&events, || {
        let text = NSString::from_str("\u{4f60}\u{597d}");
        // SAFETY: `text` is a live NSString passed to NSTextInputClient on the main thread.
        unsafe {
            host.view
                .insertText_replacementRange(&text, NSRange::new(NOT_FOUND, 0));
        }
    });
    assert!(!host.view.hasMarkedText());
    assert_eq!(
        committed
            .iter()
            .filter(|ev| matches!(ev, SurfaceInputEvent::TextCommit { text } if text == "\u{4f60}\u{597d}"))
            .count(),
        1
    );
    assert!(matches!(
        committed.first(),
        Some(SurfaceInputEvent::ImePreedit(preedit)) if preedit.text.is_empty()
    ));

    let again = take_with(&events, || {
        let text = NSString::from_str("ni");
        // SAFETY: `text` is a live NSString on the main thread.
        unsafe {
            host.view.setMarkedText_selectedRange_replacementRange(
                &text,
                NSRange::new(2, 0),
                NSRange::new(NOT_FOUND, 0),
            );
        }
    });
    assert!(host.view.hasMarkedText());
    assert_eq!(again.len(), 1);
    let cancelled = take_with(&events, || host.view.unmarkText());
    assert!(!host.view.hasMarkedText());
    assert!(matches!(
        cancelled.as_slice(),
        [SurfaceInputEvent::ImePreedit(preedit)] if preedit.text.is_empty()
    ));
}
