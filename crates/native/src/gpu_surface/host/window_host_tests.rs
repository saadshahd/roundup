use std::cell::Cell;
use std::sync::{Arc, Mutex};

use objc2::runtime::NSObjectProtocol;
use objc2::{AllocAnyThread, DefinedClass, MainThreadOnly, define_class};
use objc2_app_kit::{
    NSBackingStoreType, NSEvent, NSEventModifierFlags, NSEventType, NSTextInputClient,
    NSVisualEffectView, NSWindowStyleMask,
};
use objc2_foundation::{NSAttributedString, NSRange, NSString};

use super::super::ime_view::NOT_FOUND;
use super::super::{ImePreedit, MAC_KEYCODE_LEFT_ARROW, SurfaceInputEvent};
use super::*;

#[path = "window_host_ime_tests.rs"]
pub(crate) mod ime;

#[derive(Default)]
struct KeyWebviewState {
    chords: Cell<usize>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = KeyWebviewState]
    struct KeyWebview;

    unsafe impl NSObjectProtocol for KeyWebview {}

    impl KeyWebview {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform(&self, _event: &NSEvent) -> bool {
            self.ivars().chords.set(self.ivars().chords.get() + 1);
            true
        }
    }
);

pub(super) fn test_window(mtm: MainThreadMarker, width: f64, height: f64) -> Retained<NSWindow> {
    // SAFETY: creates a plain offscreen NSWindow on the main thread for unit verification.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(100.0, 200.0), NSSize::new(width, height)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: test owns the window handle and releases it at scope exit.
    unsafe { window.setReleasedWhenClosed(false) };
    window
}

fn make_key_event(
    window_number: isize,
    flags: NSEventModifierFlags,
    chars: &str,
    chars_no_mods: &str,
    key_code: u16,
) -> Retained<NSEvent> {
    let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        NSEventType::KeyDown,
        NSPoint::ZERO,
        flags,
        0.0,
        window_number,
        None,
        &NSString::from_str(chars),
        &NSString::from_str(chars_no_mods),
        false,
        key_code,
    );
    match event {
        Some(e) => e,
        None => unreachable!("NSEvent::keyEventWithType always succeeds for valid KeyDown"),
    }
}

pub(crate) fn p2_coordinate_flip_and_drawable_size_are_exact() {
    let rect = SurfaceRect {
        x: 240.0,
        y: 48.0,
        width: 800.0,
        height: 600.0,
    };
    assert_eq!(
        rect.to_appkit_rect(768.0, false),
        (240.0, 120.0, 800.0, 600.0)
    );
    assert_eq!(
        rect.to_appkit_rect(768.0, true),
        (240.0, 48.0, 800.0, 600.0)
    );
    assert_eq!(rect.drawable_size(2.0), (1600.0, 1200.0));
    assert_eq!(rect.drawable_size(0.0), (800.0, 600.0));
    assert_eq!(
        SurfaceRect {
            x: f64::NAN,
            y: 10.0,
            width: -5.0,
            height: 100.0
        }
        .drawable_size(2.0),
        (0.0, 0.0)
    );
}

pub(crate) fn p2_surface_composites_below_webview_and_above_vibrancy() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 1000.0, 700.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };

    let vibrancy = NSVisualEffectView::new(mtm);
    vibrancy.setFrame(content.bounds());
    content.addSubview(&vibrancy);

    let fake_webview = NSView::new(mtm);
    fake_webview.setFrame(content.bounds());
    content.addSubview(&fake_webview);

    let rect = SurfaceRect {
        x: 220.0,
        y: 40.0,
        width: 760.0,
        height: 620.0,
    };
    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&fake_webview),
        rect,
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach_to_window failed: {err}"),
    };

    let subviews = content.subviews();
    assert_eq!(subviews.len(), 3);
    let vev_idx = subviews
        .iter()
        .position(|v| std::ptr::eq(Retained::as_ptr(&v), Retained::as_ptr(&vibrancy).cast()));
    let gpu_idx = subviews
        .iter()
        .position(|v| std::ptr::eq(Retained::as_ptr(&v), host.ns_view_ptr().as_ptr().cast()));
    let wv_idx = subviews
        .iter()
        .position(|v| std::ptr::eq(Retained::as_ptr(&v), Retained::as_ptr(&fake_webview)));
    assert_eq!(vev_idx, Some(0), "NSVisualEffectView stays bottommost");
    assert_eq!(
        gpu_idx,
        Some(1),
        "GpuSurfaceView sits above vibrancy and below WKWebView"
    );
    assert_eq!(
        wv_idx,
        Some(2),
        "WKWebView stays topmost so overlays paint above Metal"
    );

    let frame = host.view.frame();
    assert_eq!(frame.origin.x, 220.0);
    assert_eq!(frame.origin.y, 40.0);
    assert_eq!(frame.size.width, 760.0);
    assert_eq!(frame.size.height, 620.0);

    let metrics = host.metrics();
    assert_eq!(metrics.scale, 2.0);
    assert_eq!(metrics.drawable_width, 1520.0);
    assert_eq!(metrics.drawable_height, 1240.0);
    assert!(metrics.visible);

    let raw = match host.window_handle() {
        Ok(h) => h.as_raw(),
        Err(err) => unreachable!("window_handle failed: {err}"),
    };
    match raw {
        RawWindowHandle::AppKit(appkit) => assert_eq!(appkit.ns_view, host.ns_view_ptr()),
        other => unreachable!("expected AppKit handle, got {other:?}"),
    }

    let backing_layer = match host.view.layer() {
        Some(layer) => layer,
        None => unreachable!("wantsLayer=YES view always has a backing CAMetalLayer"),
    };
    assert!(std::ptr::eq(
        Retained::as_ptr(&backing_layer).cast::<c_void>(),
        host.metal_layer_ptr().as_ptr()
    ));

    assert!(
        host.create_wgpu_surface().is_ok(),
        "CAMetalLayer must produce a live wgpu::Surface"
    );

    host.set_background(Rgba {
        r: 20,
        g: 24,
        b: 28,
        a: 180,
    });
    assert!(!host.view.isOpaque());
    assert!(!host.view.ivars().metal_layer.isOpaque());
    host.set_background(Rgba {
        r: 20,
        g: 24,
        b: 28,
        a: 255,
    });
    assert!(host.view.isOpaque());
    assert!(host.view.ivars().metal_layer.isOpaque());
    assert!(
        host.view.ivars().metal_layer.presentsWithTransaction(),
        "CAMetalLayer must present with CoreAnimation transactions to prevent resize wave/flash"
    );
    assert_eq!(
        host.view.ivars().metal_layer.contentsGravity().to_string(),
        "topLeft",
        "CAMetalLayer must anchor topLeft so resize never stretches existing text"
    );

    let bubble = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&fake_webview),
        SurfaceRect {
            x: 260.0,
            y: 80.0,
            width: 400.0,
            height: 300.0,
        },
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach bubble failed: {err}"),
    };
    let pos_of = |ptr: *const c_void| {
        content
            .subviews()
            .iter()
            .position(|v| std::ptr::eq(Retained::as_ptr(&v).cast::<c_void>(), ptr))
    };
    let main_ptr = host.ns_view_ptr().as_ptr();
    let bubble_ptr = bubble.ns_view_ptr().as_ptr();
    let wk_ptr = Retained::as_ptr(&fake_webview).cast::<c_void>();
    assert!(pos_of(main_ptr) < pos_of(bubble_ptr));
    assert_eq!(pos_of(bubble_ptr).map(|i| i + 1), pos_of(wk_ptr));

    assert!(host.set_rect(rect, 2.0, true).is_ok());
    assert!(pos_of(main_ptr) < pos_of(bubble_ptr));
    assert_eq!(pos_of(bubble_ptr).map(|i| i + 1), pos_of(wk_ptr));

    assert!(host.set_focused(true).unwrap_or(false));
    assert!(pos_of(bubble_ptr) < pos_of(main_ptr));
    assert_eq!(pos_of(main_ptr).map(|i| i + 1), pos_of(wk_ptr));
    assert!(host.is_focused());

    assert!(bubble.set_focused(true).unwrap_or(false));
    assert!(pos_of(main_ptr) < pos_of(bubble_ptr));
    assert_eq!(pos_of(bubble_ptr).map(|i| i + 1), pos_of(wk_ptr));
    assert!(bubble.is_focused());
}

pub(crate) fn gt4_keys_reach_the_sink_and_app_chords_yield_to_the_webview() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let webview = KeyWebview::alloc(mtm).set_ivars(KeyWebviewState::default());
    // SAFETY: `init` on an allocated NSView subclass with its ivars set.
    let webview: Retained<KeyWebview> = unsafe { msg_send![super(webview), init] };
    webview.setFrame(content.bounds());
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
            y: 0.0,
            width: 600.0,
            height: 400.0,
        },
        2.0,
        Some(sink),
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach failed: {err}"),
    };
    assert!(host.set_focused(true).unwrap_or(false));

    let take = || match events.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(e) => std::mem::take(&mut *e.into_inner()),
    };
    let key_down = |code: u16, flags: NSEventModifierFlags, chars: &str, no_mods: &str| {
        let ev = make_key_event(window.windowNumber(), flags, chars, no_mods, code);
        host.view.keyDown(&ev);
        take()
    };
    let only_key =
        |recorded: Vec<SurfaceInputEvent>| match recorded.into_iter().find_map(|ev| match ev {
            SurfaceInputEvent::KeyDown(key) => Some(key),
            _ => None,
        }) {
            Some(key) => key,
            None => unreachable!("expected one KeyDown"),
        };

    for (code, chars) in [
        (51_u16, "\u{7f}"),
        (36, "\r"),
        (53, "\u{1b}"),
        (48, "\t"),
        (123, "\u{f702}"),
    ] {
        assert_eq!(
            only_key(key_down(code, NSEventModifierFlags::empty(), chars, chars)).key_code,
            code
        );
    }

    let opt_b = only_key(key_down(11, NSEventModifierFlags::Option, "∫", "b"));
    assert_eq!(opt_b.characters_ignoring_modifiers.as_deref(), Some("b"));
    assert_eq!(opt_b.committed_text.as_deref(), Some("\u{222b}"));

    let cmd_backspace = take_with(&events, || {
        let ev = make_key_event(
            window.windowNumber(),
            NSEventModifierFlags::Command,
            "\u{7f}",
            "\u{7f}",
            51,
        );
        assert!(host.view.performKeyEquivalent(&ev));
    });
    assert!(matches!(
        cmd_backspace.as_slice(),
        [SurfaceInputEvent::KeyDown(_)]
    ));

    let cmd_k = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Command,
        "k",
        "k",
        40,
    );
    assert!(host.view.performKeyEquivalent(&cmd_k));
    assert_eq!(webview.ivars().chords.get(), 0);
    assert!(matches!(
        take().as_slice(),
        [SurfaceInputEvent::AppChord(key)] if key.key_code == 40 && key.modifiers.command
    ));

    let ctrl_cmd_j = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Control | NSEventModifierFlags::Command,
        "j",
        "j",
        38,
    );
    assert!(host.view.performKeyEquivalent(&ctrl_cmd_j));
    assert_eq!(webview.ivars().chords.get(), 0);
    assert!(matches!(
        take().as_slice(),
        [SurfaceInputEvent::AppChord(key)] if key.key_code == 38 && key.modifiers.control && key.modifiers.command
    ));

    let shift_cmd_bs = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Shift | NSEventModifierFlags::Command,
        "\u{7f}",
        "\u{7f}",
        51,
    );
    assert!(host.view.performKeyEquivalent(&shift_cmd_bs));
    assert_eq!(webview.ivars().chords.get(), 0);
    assert!(matches!(
        take().as_slice(),
        [SurfaceInputEvent::AppChord(key)] if key.key_code == 51 && key.modifiers.shift && key.modifiers.command
    ));

    host.set_reserved_chords(vec![ReservedChord {
        key: "y".to_owned(),
        shift: true,
        control: true,
        option: false,
        command: false,
    }]);
    let ctrl_shift_y = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Control | NSEventModifierFlags::Shift,
        "Y",
        "Y",
        16,
    );
    assert!(host.view.performKeyEquivalent(&ctrl_shift_y));
    assert_eq!(webview.ivars().chords.get(), 0);
    assert!(matches!(
        take().as_slice(),
        [SurfaceInputEvent::AppChord(key)] if key.key_code == 16 && key.modifiers.control && key.modifiers.shift
    ));
}

pub(super) fn attach_recording_host(
    mtm: MainThreadMarker,
    window: &Retained<NSWindow>,
) -> (
    GpuSurfaceHost,
    Retained<KeyWebview>,
    Arc<Mutex<Vec<SurfaceInputEvent>>>,
) {
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let webview = KeyWebview::alloc(mtm).set_ivars(KeyWebviewState::default());
    // SAFETY: `init` on an allocated NSView subclass with its ivars set.
    let webview: Retained<KeyWebview> = unsafe { msg_send![super(webview), init] };
    webview.setFrame(content.bounds());
    content.addSubview(&webview);
    let events: Arc<Mutex<Vec<SurfaceInputEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink: InputSink = Arc::new(move |ev| {
        if let Ok(mut guard) = sink_events.lock() {
            guard.push(ev);
        }
    });
    let host = match GpuSurfaceHost::attach_to_window(
        window,
        Some(&webview),
        SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 600.0,
            height: 400.0,
        },
        2.0,
        Some(sink),
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach failed: {err}"),
    };
    assert!(host.set_focused(true).unwrap_or(false));
    (host, webview, events)
}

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

pub(super) fn take_with<T>(
    events: &Arc<Mutex<Vec<SurfaceInputEvent>>>,
    run: impl FnOnce() -> T,
) -> Vec<SurfaceInputEvent> {
    run();
    match events.lock() {
        Ok(mut guard) => std::mem::take(&mut *guard),
        Err(e) => std::mem::take(&mut *e.into_inner()),
    }
}

pub(crate) fn p2_ime_marked_text_cursor_rect_and_focus_handoff() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 800.0, 600.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let fake_webview = NSView::new(mtm);
    fake_webview.setFrame(content.bounds());
    content.addSubview(&fake_webview);

    let events: Arc<Mutex<Vec<SurfaceInputEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink: InputSink = Arc::new(move |ev| {
        if let Ok(mut guard) = sink_events.lock() {
            guard.push(ev);
        }
    });

    let rect = SurfaceRect {
        x: 100.0,
        y: 50.0,
        width: 600.0,
        height: 400.0,
    };
    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&fake_webview),
        rect,
        2.0,
        Some(sink),
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach failed: {err}"),
    };

    let focused = match host.set_focused(true) {
        Ok(f) => f,
        Err(err) => unreachable!("set_focused(true) failed: {err}"),
    };
    assert!(focused);
    assert!(host.is_focused());

    host.set_cursor_rect(CursorRect {
        x: 16.0,
        y: 32.0,
        width: 9.0,
        height: 18.0,
    });
    // SAFETY: calling NSTextInputClient method on main thread with null out-range pointer.
    let screen_rect = unsafe {
        host.view
            .firstRectForCharacterRange_actualRange(NSRange::new(0, 0), std::ptr::null_mut())
    };
    assert_eq!(screen_rect.size.width, 9.0);
    assert_eq!(screen_rect.size.height, 18.0);

    let marked = NSAttributedString::initWithString(
        NSAttributedString::alloc(),
        &NSString::from_str("にほん"),
    );
    // SAFETY: `marked` is a live NSAttributedString passed to NSTextInputClient on the main thread.
    unsafe {
        host.view.setMarkedText_selectedRange_replacementRange(
            &marked,
            NSRange::new(3, 0),
            NSRange::new(NOT_FOUND, 0),
        );
    }
    assert!(host.view.hasMarkedText());
    assert_eq!(host.view.markedRange(), NSRange::new(0, 3));

    let committed = NSString::from_str("日本");
    // SAFETY: `committed` is a live NSString passed to NSTextInputClient on the main thread.
    unsafe {
        host.view
            .insertText_replacementRange(&committed, NSRange::new(NOT_FOUND, 0));
    }
    assert!(!host.view.hasMarkedText());
    assert_eq!(host.view.markedRange(), NSRange::new(NOT_FOUND, 0));

    let stale_marked = NSString::from_str("かな");
    // SAFETY: `stale_marked` is a live NSString on the main thread.
    unsafe {
        host.view.setMarkedText_selectedRange_replacementRange(
            &stale_marked,
            NSRange::new(2, 0),
            NSRange::new(NOT_FOUND, 0),
        );
    }
    assert!(host.view.hasMarkedText());

    let cmd_k = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Command,
        "k",
        "k",
        40,
    );
    assert!(
        host.view.performKeyEquivalent(&cmd_k),
        "Cmd+K is forwarded as an AppChord to registerKeys"
    );
    let cmd_left = make_key_event(
        window.windowNumber(),
        NSEventModifierFlags::Command,
        "",
        "",
        MAC_KEYCODE_LEFT_ARROW,
    );
    assert!(
        host.view.performKeyEquivalent(&cmd_left),
        "Cmd+Left Mac editing key stays in terminal"
    );

    if let Err(err) = host.set_rect(rect, 2.0, false) {
        unreachable!("set_rect(visible=false) failed: {err}");
    }
    assert!(!host.is_focused());
    assert!(!host.view.hasMarkedText());

    let recorded = match events.lock() {
        Ok(g) => g.clone(),
        Err(e) => e.into_inner().clone(),
    };
    assert!(recorded.contains(&SurfaceInputEvent::FocusChanged { focused: true }));
    assert!(
        recorded.contains(&SurfaceInputEvent::ImePreedit(ImePreedit {
            text: "にほん".to_owned(),
            selected_start: 3,
            selected_length: 0,
        }))
    );
    assert!(recorded.contains(&SurfaceInputEvent::TextCommit {
        text: "日本".to_owned(),
    }));
    assert!(
        recorded
            .iter()
            .any(|ev| matches!(ev, SurfaceInputEvent::AppChord(_)))
    );
    assert!(recorded.iter().any(|ev| matches!(
        ev,
        SurfaceInputEvent::KeyDown(k) if k.key_code == MAC_KEYCODE_LEFT_ARROW
    )));
    assert!(recorded.contains(&SurfaceInputEvent::FocusChanged { focused: false }));
}

pub(crate) fn gt3_zero_rect_opaque_and_zorder_recovery() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 900.0, 640.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };

    let vibrancy = NSVisualEffectView::new(mtm);
    vibrancy.setFrame(content.bounds());
    content.addSubview(&vibrancy);

    let fake_webview = NSView::new(mtm);
    fake_webview.setFrame(content.bounds());
    content.addSubview(&fake_webview);

    let zero = SurfaceRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&fake_webview),
        zero,
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach_to_window with 0x0 rect failed: {err}"),
    };
    assert!(
        !host.metrics().visible,
        "attaching with a 0x0 rect must keep the native surface hidden"
    );

    let live_rect = SurfaceRect {
        x: 200.0,
        y: 40.0,
        width: 680.0,
        height: 560.0,
    };
    host.set_background(Rgba {
        r: 20,
        g: 24,
        b: 28,
        a: 255,
    });
    assert!(host.view.ivars().metal_layer.isOpaque());

    content.addSubview_positioned_relativeTo(
        &host.view,
        NSWindowOrderingMode::Below,
        Some(&vibrancy),
    );
    let pos_of = |ptr: *const c_void| {
        content
            .subviews()
            .iter()
            .position(|v| std::ptr::eq(Retained::as_ptr(&v).cast::<c_void>(), ptr))
    };
    let vev_ptr = Retained::as_ptr(&vibrancy).cast::<c_void>();
    let gpu_ptr = host.ns_view_ptr().as_ptr();
    let wk_ptr = Retained::as_ptr(&fake_webview).cast::<c_void>();
    assert!(pos_of(gpu_ptr) < pos_of(vev_ptr));

    let z_order_during_resize = match host.sync_rect_with_callback(live_rect, 2.0, true, || {
        host.view.ivars().metal_layer.setOpaque(false);
        (pos_of(vev_ptr), pos_of(gpu_ptr), pos_of(wk_ptr))
    }) {
        Ok(order) => order,
        Err(err) => unreachable!("sync_rect_with_callback failed: {err}"),
    };
    assert!(
        z_order_during_resize.0 < z_order_during_resize.1
            && z_order_during_resize.1 < z_order_during_resize.2,
        "z-order must be above vibrancy and below WKWebView before on_resize commits the drawable"
    );
    assert!(host.metrics().visible);
    assert!(
        host.view.ivars().metal_layer.isOpaque(),
        "CAMetalLayer opaque flag must be restored after wgpu configure clears it during resize"
    );

    if let Err(err) = host.set_rect(zero, 2.0, true) {
        unreachable!("set_rect(0x0) failed: {err}");
    }
    assert!(!host.metrics().visible);
}

pub(crate) fn gt3_webview_origin_window_resize_and_backing_scale_resync() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window = test_window(mtm, 1000.0, 700.0);
    let Some(content) = window.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };

    let fake_webview = NSView::new(mtm);
    fake_webview.setFrame(NSRect::new(
        NSPoint::new(16.0, 24.0),
        NSSize::new(960.0, 640.0),
    ));
    content.addSubview(&fake_webview);

    let rect = SurfaceRect {
        x: 200.0,
        y: 40.0,
        width: 720.0,
        height: 500.0,
    };
    let host = match GpuSurfaceHost::attach_to_window(
        &window,
        Some(&fake_webview),
        rect,
        2.0,
        None,
        mtm,
    ) {
        Ok(h) => h,
        Err(err) => unreachable!("attach failed: {err}"),
    };

    let frame = host.view.frame();
    assert_eq!(frame.origin.x, 216.0, "frame x offsets by webview origin.x");
    assert_eq!(
        frame.origin.y, 124.0,
        "frame y flips within webview bounds (640 - 40 - 500 = 100) plus webview origin.y (24)"
    );
    assert_eq!(frame.size.width, 720.0);
    assert_eq!(frame.size.height, 500.0);

    fake_webview.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(1000.0, 900.0),
    ));
    if let Err(err) = host.set_rect(rect, 1.0, true) {
        unreachable!("set_rect after webview resize failed: {err}");
    }
    let resynced = host.metrics();
    let after_resize = host.view.frame();
    assert_eq!(after_resize.origin.x, 200.0);
    assert_eq!(
        after_resize.origin.y, 360.0,
        "set_rect recomputes unflipped origin.y for 900pt webview height (900 - 40 - 500)"
    );
    assert_eq!(resynced.scale, 1.0);
    assert_eq!(resynced.drawable_width, 720.0);
    assert_eq!(resynced.drawable_height, 500.0);
    assert!(resynced.visible);

    let restored = host.sync_rect_with_callback(rect, 2.0, true, || {
        host.view.ivars().metal_layer.setContentsScale(1.0);
        host.view
            .ivars()
            .metal_layer
            .setDrawableSize(NSSize::new(360.0, 250.0));
        host.view.ivars().metal_layer.setOpaque(false);
    });
    assert!(restored.is_ok());
    let metrics = host.metrics();
    assert_eq!(metrics.scale, 2.0);
    assert_eq!(metrics.drawable_width, 1440.0);
    assert_eq!(metrics.drawable_height, 1000.0);
    assert!(host.view.ivars().metal_layer.isOpaque());

    // SAFETY: directly invokes AppKit's `viewDidChangeBackingProperties` override on the main thread.
    unsafe {
        let _: () = msg_send![&*host.view, viewDidChangeBackingProperties];
    }
    let backing = sanitize_scale(window.backingScaleFactor());
    let after_backing = host.metrics();
    assert_eq!(after_backing.scale, backing);
    assert_eq!(after_backing.drawable_width, (720.0 * backing).round());
    assert_eq!(after_backing.drawable_height, (500.0 * backing).round());
}

pub(crate) fn gt3a_window_resync_scopes_to_target_window_and_preserves_hidden_surfaces() {
    let Some(mtm) = MainThreadMarker::new() else {
        unreachable!("main-thread test harness");
    };
    let window_a = test_window(mtm, 1000.0, 700.0);
    let window_b = test_window(mtm, 900.0, 600.0);
    let Some(content_a) = window_a.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };
    let Some(content_b) = window_b.contentView() else {
        unreachable!("NSWindow always has a contentView");
    };

    let wk_a = NSView::new(mtm);
    wk_a.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(1000.0, 700.0),
    ));
    content_a.addSubview(&wk_a);

    let wk_b = NSView::new(mtm);
    wk_b.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(900.0, 600.0),
    ));
    content_b.addSubview(&wk_b);

    let rect = SurfaceRect {
        x: 120.0,
        y: 38.0,
        width: 700.0,
        height: 450.0,
    };
    let attach = |win: &NSWindow, wk: &NSView| {
        GpuSurfaceHost::attach_to_window(win, Some(wk), rect, 2.0, None, mtm)
            .unwrap_or_else(|err| unreachable!("attach failed: {err}"))
    };
    let visible_a = attach(&window_a, &wk_a);
    let hidden_a = attach(&window_a, &wk_a);
    assert!(hidden_a.set_rect(rect, 2.0, false).is_ok());
    let visible_b = attach(&window_b, &wk_b);

    SURFACES.with(|surfaces| {
        let mut map = surfaces.borrow_mut();
        map.insert("win-a-vis".to_owned(), visible_a);
        map.insert("win-a-hid".to_owned(), hidden_a);
        map.insert("win-b-vis".to_owned(), visible_b);
    });

    wk_a.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(1000.0, 860.0),
    ));
    let target_ptr = Retained::as_ptr(&window_a).cast::<c_void>();
    let after_resize =
        resync_window_ptr(target_ptr, None).unwrap_or_else(|err| unreachable!("{err}"));
    assert_eq!(after_resize.len(), 2);
    assert!(after_resize.iter().all(|(id, _)| id != "win-b-vis"));
    SURFACES.with(|surfaces| {
        let map = surfaces.borrow();
        if let Some(a_vis) = map.get("win-a-vis") {
            assert_eq!(a_vis.view.frame().origin.y, 372.0);
            assert_eq!(a_vis.view.ivars().metal_layer.contentsScale(), 2.0);
            assert_eq!(
                a_vis.view.ivars().metal_layer.drawableSize(),
                NSSize::new(1400.0, 900.0)
            );
        }
    });

    let resynced =
        resync_window_ptr(target_ptr, Some(1.0)).unwrap_or_else(|err| unreachable!("{err}"));
    assert_eq!(resynced.len(), 2);
    assert!(resynced.iter().all(|(id, _)| id != "win-b-vis"));

    SURFACES.with(|surfaces| {
        let mut map = surfaces.borrow_mut();
        if let Some(a_vis) = map.get("win-a-vis") {
            let layer = &a_vis.view.ivars().metal_layer;
            assert_eq!(layer.contentsScale(), 1.0);
            assert_eq!(layer.drawableSize(), NSSize::new(700.0, 450.0));
            // SAFETY: directly invokes AppKit's `viewDidChangeBackingProperties` override on the main thread.
            unsafe {
                let _: () = msg_send![&*a_vis.view, viewDidChangeBackingProperties];
            }
            let backing = sanitize_scale(window_a.backingScaleFactor());
            assert_eq!(layer.contentsScale(), backing);
            assert_eq!(
                layer.drawableSize(),
                NSSize::new((700.0 * backing).round(), (450.0 * backing).round())
            );
        }
        assert!(map.get("win-a-hid").is_some_and(|h| h.view.isHidden()));
        assert!(
            map.get("win-b-vis")
                .is_some_and(|h| h.view.ivars().metal_layer.contentsScale() == 2.0)
        );
        map.remove("win-a-vis");
        map.remove("win-a-hid");
        map.remove("win-b-vis");
    });
}
