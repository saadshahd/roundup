#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::{Arc, Mutex};

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, NSObjectProtocol};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventModifierFlags, NSEventType, NSResponder, NSTextView,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::super::SurfaceInputEvent;
use super::*;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct AcceptingWebview;

    unsafe impl NSObjectProtocol for AcceptingWebview {}

    impl AcceptingWebview {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }
    }
);

fn new_accepting_webview(mtm: MainThreadMarker, bounds: NSRect) -> Retained<NSView> {
    let view = AcceptingWebview::alloc(mtm).set_ivars(());
    // SAFETY: `initWithFrame:` is the designated initializer for `NSView` subclasses on the main thread.
    let view: Retained<AcceptingWebview> = unsafe { msg_send![super(view), initWithFrame: bounds] };
    Retained::into_super(view)
}

fn test_window(mtm: MainThreadMarker) -> Retained<NSWindow> {
    // SAFETY: creates a plain offscreen NSWindow on the main thread for responder verification.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(800.0, 600.0)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: test owns the window handle and releases it at scope exit.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

fn responder_is(window: &NSWindow, target: &NSResponder) -> bool {
    window
        .firstResponder()
        .is_some_and(|current| std::ptr::eq(Retained::as_ptr(&current), std::ptr::from_ref(target)))
}

fn cmd_f_event(window_number: isize) -> Retained<NSEvent> {
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        NSEventModifierFlags::Command,
        0.0,
        window_number,
        None,
        &NSString::from_str("f"),
        &NSString::from_str("f"),
        false,
        3,
    );
    match event {
        Some(e) => e,
        None => unreachable!("NSEvent::keyEventWithType succeeds for Cmd+F"),
    }
}

pub(crate) fn gt4_set_focused_false_restores_webview_first_responder_and_stops_key_capture() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let webview = new_accepting_webview(mtm, content.bounds());
    content.addSubview(&webview);

    let events: Arc<Mutex<Vec<SurfaceInputEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink: InputSink = Arc::new(move |ev| {
        if let Ok(mut guard) = sink_events.lock() {
            guard.push(ev);
        }
    });
    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&webview),
        SurfaceRect {
            x: 0.0,
            y: 32.0,
            width: 800.0,
            height: 568.0,
        },
        2.0,
        Some(sink),
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach_to_window failed: {err}"),
    };

    assert!(host.set_focused(true).unwrap_or(false));
    assert!(host.is_focused());
    assert!(responder_is(&window, &host.view));

    assert!(!host.set_focused(false).unwrap_or(true));
    assert!(!host.is_focused());
    assert!(
        responder_is(&window, &webview),
        "set_focused(false) must hand NSWindow.firstResponder back to the webview"
    );
    assert!(
        !host
            .view
            .performKeyEquivalent(&cmd_f_event(window.windowNumber())),
        "GpuSurfaceView must stop claiming key equivalents after resigning firstResponder"
    );

    let recorded = match events.lock() {
        Ok(g) => g.clone(),
        Err(e) => e.into_inner().clone(),
    };
    assert!(recorded.contains(&SurfaceInputEvent::FocusChanged { focused: true }));
    assert!(recorded.contains(&SurfaceInputEvent::FocusChanged { focused: false }));
}

pub(crate) fn gt4_restore_webview_focus_preserves_sibling_surface_and_native_editor() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let webview = new_accepting_webview(mtm, content.bounds());
    content.addSubview(&webview);

    let rect = SurfaceRect {
        x: 0.0,
        y: 32.0,
        width: 800.0,
        height: 568.0,
    };
    let center =
        match GpuSurfaceHost::attach_to_window(&window, Some(&webview), rect, 2.0, None, mtm) {
            Ok(h) => h,
            Err(err) => unreachable!("attach center failed: {err}"),
        };
    let bubble =
        match GpuSurfaceHost::attach_to_window(&window, Some(&webview), rect, 2.0, None, mtm) {
            Ok(h) => h,
            Err(err) => unreachable!("attach bubble failed: {err}"),
        };

    assert!(bubble.set_focused(true).unwrap_or(false));
    assert!(responder_is(&window, &bubble.view));
    assert!(!center.set_focused(false).unwrap_or(true));
    assert!(
        responder_is(&window, &bubble.view),
        "releasing center surface must not steal firstResponder from a focused Bubble surface"
    );

    let editor = NSTextView::new(mtm);
    content.addSubview(&editor);
    assert!(window.makeFirstResponder(Some(&editor)));
    assert!(responder_is(&window, &editor));
    assert!(!bubble.set_focused(false).unwrap_or(true));
    assert!(
        responder_is(&window, &editor),
        "releasing a surface must not steal firstResponder from an active native editor"
    );
}

pub(crate) fn gt4_restore_webview_focus_recovers_orphaned_window_first_responder() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let webview = new_accepting_webview(mtm, content.bounds());
    content.addSubview(&webview);

    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&webview),
        SurfaceRect {
            x: 0.0,
            y: 32.0,
            width: 800.0,
            height: 568.0,
        },
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach failed: {err}"),
    };

    assert!(window.makeFirstResponder(None));
    assert!(responder_is(&window, &window));
    assert!(!host.set_focused(false).unwrap_or(true));
    assert!(
        responder_is(&window, &webview),
        "set_focused(false) must restore webview when NSWindow itself holds an orphaned firstResponder"
    );
}

pub(crate) fn gt4_restore_webview_focus_falls_back_to_wkwebview_in_content_view() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let Some(wk_class) = AnyClass::get(c"WKWebView") else {
        return;
    };
    // SAFETY: instantiating a `WKWebView` via `alloc`/`initWithFrame:` on the main thread;
    // `initWithFrame:` returns a +1 retained object which `Retained::from_raw` takes ownership of.
    let Some(wk_view) = (unsafe {
        let allocated: *mut NSView = msg_send![wk_class, alloc];
        let raw: *mut NSView = msg_send![allocated, initWithFrame: content.bounds()];
        Retained::from_raw(raw)
    }) else {
        unreachable!("WKWebView initWithFrame: returned null");
    };
    content.addSubview(&wk_view);

    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        None,
        SurfaceRect {
            x: 0.0,
            y: 32.0,
            width: 800.0,
            height: 568.0,
        },
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach with WKWebView failed: {err}"),
    };

    // Simulate a cleared weak webview reference so `restore_webview_focus` must use `find_wk_webview`.
    *host.view.ivars().webview.borrow_mut() = None;
    assert!(host.set_focused(true).unwrap_or(false));
    assert!(responder_is(&window, &host.view));

    assert!(!host.set_focused(false).unwrap_or(true));
    assert!(
        responder_is(&window, &wk_view),
        "restore_webview_focus must fall back to find_wk_webview when the stored weak ref is absent"
    );
}
