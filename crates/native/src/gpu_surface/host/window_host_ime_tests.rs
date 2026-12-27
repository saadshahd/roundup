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

pub(crate) fn gt11_gt19_cursor_rect_updates_off_main_thread_without_blocking() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 1000.0, 700.0);
    let rect = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 500.0,
    };
    let host = match GpuSurfaceHost::attach_to_window(&window, None, rect, 2.0, None, mtm) {
        Ok(host) => host,
        Err(err) => unreachable!("attach failed: {err}"),
    };
    let id = "cursor-bg-update";
    register_cursor_slot(id, Arc::clone(&host.view.ivars().cursor_rect));

    std::thread::scope(|scope| {
        scope.spawn(|| {
            for step in 0..2_000u32 {
                let next = CursorRect {
                    x: 16.0,
                    y: f64::from(step),
                    width: 8.0,
                    height: 18.0,
                };
                assert!(update_cursor_slot(id, next).is_ok());
            }
        });
    });

    let recorded = *host
        .view
        .ivars()
        .cursor_rect
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    assert_eq!(
        recorded,
        CursorRect {
            x: 16.0,
            y: 1999.0,
            width: 8.0,
            height: 18.0,
        }
    );

    unregister_cursor_slot(id);
    assert!(matches!(
        update_cursor_slot(id, CursorRect::default()),
        Err(SurfaceError::NotFound(_))
    ));
}
