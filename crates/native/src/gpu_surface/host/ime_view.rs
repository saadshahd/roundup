#![deny(clippy::undocumented_unsafe_blocks)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gpu_terminal_host::mac_keys::{KeyOwner, ReservedKeys};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObjectProtocol, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSEvent, NSEventModifierFlags,
    NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString,
    NSPasteboardTypeTIFF, NSResponder, NSTextInputClient, NSTextInputContext, NSView,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSAttributedStringKey, NSDictionary, NSNotFound, NSNull, NSPoint,
    NSRange, NSRangePointer, NSRect, NSSize, NSString, NSUInteger, NSURL,
};
use objc2_quartz_core::{CALayer, CAMetalLayer, CATransaction};

use super::{
    CursorRect, ImePreedit, InputSink, KeyEvent, KeyModifiers, PinchEvent, PointerButton,
    PointerEvent, PointerKind, ScrollEvent, SurfaceInputEvent, appkit_point_to_css, sanitize_scale,
};

pub(super) const NOT_FOUND: usize = NSNotFound as usize;

struct ImeState {
    marked_text: String,
    selected_range: NSRange,
    in_key_down: bool,
    committed_in_key_down: Option<String>,
    selector_in_key_down: Option<String>,
    marked_changed_in_key_down: bool,
}

impl Default for ImeState {
    fn default() -> Self {
        Self {
            marked_text: String::new(),
            selected_range: NSRange::new(NOT_FOUND, 0),
            in_key_down: false,
            committed_in_key_down: None,
            selector_in_key_down: None,
            marked_changed_in_key_down: false,
        }
    }
}

pub(super) struct SurfaceIvars {
    pub(super) metal_layer: Retained<CAMetalLayer>,
    pub(super) webview: RefCell<Option<Weak<NSView>>>,
    on_input: RefCell<Option<InputSink>>,
    pub(super) cursor_rect: Arc<Mutex<CursorRect>>,
    pub(super) opaque: Cell<bool>,
    pub(super) scale: Cell<f64>,
    ime: RefCell<ImeState>,
    pub(super) reserved_keys: RefCell<ReservedKeys>,
    pressed_keys: RefCell<HashMap<u16, KeyOwner>>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SurfaceIvars]
    pub(super) struct GpuSurfaceView;

    unsafe impl NSObjectProtocol for GpuSurfaceView {}

    unsafe impl NSTextInputClient for GpuSurfaceView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text_replacement_range(
            &self,
            string: &AnyObject,
            _replacement_range: NSRange,
        ) {
            let text = extract_objc_string(string);
            let mut had_marked = false;
            let in_key_down = {
                let mut ime = self.ivars().ime.borrow_mut();
                if !ime.marked_text.is_empty() {
                    ime.marked_text.clear();
                    ime.selected_range = NSRange::new(NOT_FOUND, 0);
                    had_marked = true;
                }
                if ime.in_key_down {
                    ime.committed_in_key_down = Some(text.clone());
                    true
                } else {
                    false
                }
            };
            if had_marked {
                self.emit(SurfaceInputEvent::ImePreedit(ImePreedit::default()));
            }
            if !in_key_down && !text.is_empty() {
                self.emit(SurfaceInputEvent::TextCommit { text });
            }
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command_by_selector(&self, selector: Sel) {
            let name = selector.name().to_string_lossy().into_owned();
            let mut ime = self.ivars().ime.borrow_mut();
            if ime.in_key_down {
                ime.selector_in_key_down = Some(name);
            }
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(
            &self,
            string: &AnyObject,
            selected_range: NSRange,
            _replacement_range: NSRange,
        ) {
            let text = extract_objc_string(string);
            {
                let mut ime = self.ivars().ime.borrow_mut();
                ime.marked_text.clone_from(&text);
                ime.selected_range = if text.is_empty() {
                    NSRange::new(NOT_FOUND, 0)
                } else {
                    selected_range
                };
                if ime.in_key_down {
                    ime.marked_changed_in_key_down = true;
                }
            }
            self.emit(SurfaceInputEvent::ImePreedit(ImePreedit {
                text,
                selected_start: selected_range.location,
                selected_length: selected_range.length,
            }));
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            let had_marked = {
                let mut ime = self.ivars().ime.borrow_mut();
                let was_marked = !ime.marked_text.is_empty();
                ime.marked_text.clear();
                ime.selected_range = NSRange::new(NOT_FOUND, 0);
                was_marked
            };
            if had_marked {
                self.emit(SurfaceInputEvent::ImePreedit(ImePreedit::default()));
            }
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            self.ivars().ime.borrow().selected_range
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            let ime = self.ivars().ime.borrow();
            if ime.marked_text.is_empty() {
                NSRange::new(NOT_FOUND, 0)
            } else {
                NSRange::new(0, ime.marked_text.encode_utf16().count())
            }
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            !self.ivars().ime.borrow().marked_text.is_empty()
        }

        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring_for_proposed_range(
            &self,
            _range: NSRange,
            actual_range: NSRangePointer,
        ) -> Option<Retained<NSAttributedString>> {
            if !actual_range.is_null() {
                // SAFETY: AppKit supplies a valid writable NSRange pointer when non-null.
                unsafe {
                    *actual_range = NSRange::new(NOT_FOUND, 0);
                }
            }
            None
        }

        #[unsafe(method_id(validAttributesForMarkedText))]
        fn valid_attributes_for_marked_text(&self) -> Retained<NSArray<NSAttributedStringKey>> {
            NSArray::new()
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect_for_character_range(
            &self,
            range: NSRange,
            actual_range: NSRangePointer,
        ) -> NSRect {
            if !actual_range.is_null() {
                // SAFETY: AppKit supplies a valid writable NSRange pointer when non-null.
                unsafe {
                    *actual_range = NSRange::new(range.location, 0);
                }
            }
            self.cursor_screen_rect()
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index_for_point(&self, _point: NSPoint) -> NSUInteger {
            NOT_FOUND
        }
    }

    impl GpuSurfaceView {
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method_id(makeBackingLayer))]
        fn make_backing_layer(&self) -> Retained<CALayer> {
            Retained::into_super(self.ivars().metal_layer.clone())
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            self.ivars().opaque.get()
        }

        #[unsafe(method(viewDidChangeBackingProperties))]
        fn view_did_change_backing_properties(&self) {
            // SAFETY: forwarding `viewDidChangeBackingProperties` to `super` (`NSView`) on the main thread.
            unsafe {
                let _: () = msg_send![super(self), viewDidChangeBackingProperties];
            }
            let Some(window) = self.window() else {
                return;
            };
            let backing = window.backingScaleFactor();
            if !backing.is_finite() || backing <= 0.0 {
                return;
            }
            let scale = sanitize_scale(backing);
            self.ivars().scale.set(scale);
            let bounds = self.bounds();
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            let metal = &self.ivars().metal_layer;
            if (metal.contentsScale() - scale).abs() >= f64::EPSILON {
                metal.setContentsScale(scale);
            }
            if !self.isHidden() && bounds.size.width > 0.0 && bounds.size.height > 0.0 {
                let px_w = (bounds.size.width * scale).round().max(1.0);
                let px_h = (bounds.size.height * scale).round().max(1.0);
                let cur = metal.drawableSize();
                if (cur.width - px_w).abs() >= 0.5 || (cur.height - px_h).abs() >= 0.5 {
                    metal.setDrawableSize(NSSize::new(px_w, px_h));
                }
            }
            CATransaction::commit();
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            !self.isHidden()
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            // SAFETY: forwarding `becomeFirstResponder` to `super` (`NSView`) on the main thread.
            let ok: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            if ok {
                self.emit(SurfaceInputEvent::FocusChanged { focused: true });
            }
            ok
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            // SAFETY: forwarding `resignFirstResponder` to `super` (`NSView`) on the main thread.
            let ok: bool = unsafe { msg_send![super(self), resignFirstResponder] };
            if ok {
                let had_marked = {
                    let mut ime = self.ivars().ime.borrow_mut();
                    let was_marked = !ime.marked_text.is_empty();
                    ime.marked_text.clear();
                    ime.selected_range = NSRange::new(NOT_FOUND, 0);
                    was_marked
                };
                if had_marked {
                    if let Some(context) = NSTextInputContext::currentInputContext(self.mtm()) {
                        context.discardMarkedText();
                    }
                    self.emit(SurfaceInputEvent::ImePreedit(ImePreedit::default()));
                }
                self.ivars().pressed_keys.borrow_mut().clear();
                self.emit(SurfaceInputEvent::FocusChanged { focused: false });
            }
            ok
        }

        #[unsafe(method(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> *mut NSView {
            if self.isHidden() {
                return std::ptr::null_mut();
            }
            // SAFETY: `hitTest:` on super (`NSView`) returns a borrowed subview or null.
            unsafe { msg_send![super(self), hitTest: point] }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            self.handle_key_equivalent(event)
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if self.handed_to_app(event) {
                return;
            }
            let was_marked = {
                let mut ime = self.ivars().ime.borrow_mut();
                let marked = !ime.marked_text.is_empty();
                ime.in_key_down = true;
                ime.committed_in_key_down = None;
                ime.selector_in_key_down = None;
                ime.marked_changed_in_key_down = false;
                marked
            };

            let events = NSArray::from_slice(&[event]);
            self.interpretKeyEvents(&events);

            let (committed, selector, marked_changed, is_marked_now) = {
                let mut ime = self.ivars().ime.borrow_mut();
                ime.in_key_down = false;
                (
                    ime.committed_in_key_down.take(),
                    ime.selector_in_key_down.take(),
                    ime.marked_changed_in_key_down,
                    !ime.marked_text.is_empty(),
                )
            };

            if was_marked {
                if let Some(text) = committed
                    && !text.is_empty()
                {
                    self.emit(SurfaceInputEvent::TextCommit { text });
                }
                return;
            }

            if is_marked_now && marked_changed {
                return;
            }

            let payload = key_event_from_ns_event(event, committed, selector);
            self.emit(SurfaceInputEvent::KeyDown(payload));
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: &AnyObject) {
            self.emit(SurfaceInputEvent::Copy);
        }

        #[unsafe(method(paste:))]
        fn paste(&self, _sender: &AnyObject) {
            let pasteboard = NSPasteboard::generalPasteboard();
            let paths = pasteboard_files(&pasteboard);
            if !paths.is_empty() {
                self.emit(SurfaceInputEvent::PasteFiles { paths });
            } else if let Some(text) = pasteboard_text(&pasteboard) {
                self.emit(SurfaceInputEvent::Paste { text });
            } else if let Some(png) = pasteboard_png(&pasteboard) {
                self.emit(SurfaceInputEvent::PasteImage { png });
            }
        }

        #[unsafe(method(keyUp:))]
        fn key_up(&self, event: &NSEvent) {
            let owner = self.ivars().pressed_keys.borrow_mut().remove(&event.keyCode());
            if owner.is_some_and(|owner| owner != KeyOwner::Terminal) {
                return;
            }
            let payload = key_event_from_ns_event(event, None, None);
            self.emit(SurfaceInputEvent::KeyUp(payload));
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, event: &NSEvent) {
            let modifiers = modifiers_from_flags(event.modifierFlags());
            self.emit(SurfaceInputEvent::ModifiersChanged(modifiers));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Down, PointerButton::Left);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Up, PointerButton::Left);
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Dragged, PointerButton::Left);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Down, PointerButton::Right);
        }

        #[unsafe(method(rightMouseUp:))]
        fn right_mouse_up(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Up, PointerButton::Right);
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, event: &NSEvent) {
            let button = pointer_button_from_number(event.buttonNumber());
            self.emit_pointer(event, PointerKind::Down, button);
        }

        #[unsafe(method(otherMouseUp:))]
        fn other_mouse_up(&self, event: &NSEvent) {
            let button = pointer_button_from_number(event.buttonNumber());
            self.emit_pointer(event, PointerKind::Up, button);
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.emit_pointer(event, PointerKind::Moved, PointerButton::Left);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let (x, y) = self.event_css_point(event);
            self.emit(SurfaceInputEvent::Scroll(ScrollEvent {
                delta_x: event.scrollingDeltaX(),
                delta_y: event.scrollingDeltaY(),
                has_precise_scrolling_deltas: event.hasPreciseScrollingDeltas(),
                x,
                y,
                modifiers: modifiers_from_flags(event.modifierFlags()),
            }));
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify_with_event(&self, event: &NSEvent) {
            let (x, y) = self.event_css_point(event);
            self.emit(SurfaceInputEvent::Pinch(PinchEvent {
                magnification: event.magnification(),
                x,
                y,
                modifiers: modifiers_from_flags(event.modifierFlags()),
            }));
        }
    }
);

impl GpuSurfaceView {
    pub(super) fn new(mtm: MainThreadMarker, on_input: Option<InputSink>) -> Retained<Self> {
        let metal_layer = create_metal_layer();
        let view = Self::alloc(mtm).set_ivars(SurfaceIvars {
            metal_layer: metal_layer.clone(),
            webview: RefCell::new(None),
            on_input: RefCell::new(on_input),
            cursor_rect: Arc::new(Mutex::new(CursorRect::default())),
            opaque: Cell::new(true),
            scale: Cell::new(1.0),
            ime: RefCell::new(ImeState::default()),
            reserved_keys: RefCell::new(ReservedKeys::default()),
            pressed_keys: RefCell::new(HashMap::new()),
        });
        // SAFETY: `initWithFrame:` is the designated initializer for `NSView` subclasses.
        let view: Retained<Self> = unsafe { msg_send![super(view), initWithFrame: NSRect::ZERO] };
        view.setLayer(Some(&metal_layer));
        view.setWantsLayer(true);
        view
    }

    fn emit(&self, event: SurfaceInputEvent) {
        let sink = self.ivars().on_input.borrow().clone();
        if let Some(sink) = sink {
            sink(event);
        }
    }

    fn handle_key_equivalent(&self, event: &NSEvent) -> bool {
        if !self.is_first_responder() {
            return false;
        }
        if self.handed_to_app(event) {
            return true;
        }
        let press = key_event_from_ns_event(event, None, None);
        if press.modifiers.command {
            self.emit(SurfaceInputEvent::KeyDown(press));
            return true;
        }
        false
    }

    fn handed_to_app(&self, event: &NSEvent) -> bool {
        let press = key_event_from_ns_event(event, None, None);
        match self.owner_of(&press) {
            KeyOwner::Terminal => return false,
            KeyOwner::MenuThenApp
                if NSApplication::sharedApplication(self.mtm())
                    .mainMenu()
                    .is_some_and(|menu| menu.performKeyEquivalent(event)) => {}
            KeyOwner::MenuThenApp | KeyOwner::App => {
                self.emit(SurfaceInputEvent::AppChord(press));
            }
        }
        true
    }

    fn owner_of(&self, press: &KeyEvent) -> KeyOwner {
        let mut pressed = self.ivars().pressed_keys.borrow_mut();
        if press.is_repeat
            && let Some(owner) = pressed.get(&press.key_code)
        {
            return *owner;
        }
        let mut reserved = self.ivars().reserved_keys.borrow_mut();
        let owner = press.owner(&reserved);
        reserved.next_key = false;
        pressed.insert(press.key_code, owner);
        owner
    }

    pub(super) fn is_first_responder(&self) -> bool {
        self.window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|responder| {
                std::ptr::eq(
                    Retained::as_ptr(&responder),
                    std::ptr::from_ref(self).cast::<NSResponder>(),
                )
            })
    }

    fn cursor_screen_rect(&self) -> NSRect {
        let bounds = self.bounds();
        let cursor = *self
            .ivars()
            .cursor_rect
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let (x, y, width, height) = cursor.to_view_local(bounds.size.height, self.isFlipped());
        let local = NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
        let Some(window) = self.window() else {
            return local;
        };
        let in_window = self.convertRect_toView(local, None);
        window.convertRectToScreen(in_window)
    }

    fn event_css_point(&self, event: &NSEvent) -> (f64, f64) {
        let local = self.convertPoint_fromView(event.locationInWindow(), None);
        let bounds = self.bounds();
        appkit_point_to_css(local.x, local.y, bounds.size.height, self.isFlipped())
    }

    fn emit_pointer(&self, event: &NSEvent, kind: PointerKind, button: PointerButton) {
        let (x, y) = self.event_css_point(event);
        self.emit(SurfaceInputEvent::Pointer(PointerEvent {
            kind,
            button,
            x,
            y,
            click_count: event.clickCount(),
            modifiers: modifiers_from_flags(event.modifierFlags()),
        }));
    }

    pub(super) fn restore_webview_focus(&self) {
        let Some(window) = self.window() else {
            return;
        };
        let current = window.firstResponder();
        let owns_responder = current.as_ref().is_some_and(|responder| {
            std::ptr::eq(
                Retained::as_ptr(responder),
                std::ptr::from_ref(self).cast::<NSResponder>(),
            )
        });
        let window_is_responder = current.as_ref().is_some_and(|responder| {
            std::ptr::eq(
                Retained::as_ptr(responder),
                Retained::as_ptr(&window).cast::<NSResponder>(),
            )
        });
        if !owns_responder && !window_is_responder {
            return;
        }
        let webview = self
            .ivars()
            .webview
            .borrow()
            .as_ref()
            .and_then(Weak::load)
            .or_else(|| {
                window
                    .contentView()
                    .and_then(|content| super::window_host::find_wk_webview(&content))
            });
        if let Some(webview) = webview {
            window.makeFirstResponder(Some(&webview));
        } else if owns_responder {
            window.makeFirstResponder(None);
        }
    }
}

fn create_metal_layer() -> Retained<CAMetalLayer> {
    let layer = CAMetalLayer::new();
    let null_action = NSNull::null();
    let keys: [&NSString; 10] = [
        &NSString::from_str("bounds"),
        &NSString::from_str("position"),
        &NSString::from_str("frame"),
        &NSString::from_str("contentsScale"),
        &NSString::from_str("contentsGravity"),
        &NSString::from_str("drawableSize"),
        &NSString::from_str("hidden"),
        &NSString::from_str("opacity"),
        &NSString::from_str("backgroundColor"),
        &NSString::from_str("sublayers"),
    ];
    let key_refs: Vec<&NSString> = keys.to_vec();
    let value_refs: Vec<&objc2::runtime::ProtocolObject<dyn objc2_quartz_core::CAAction>> =
        vec![objc2::runtime::ProtocolObject::from_ref(&*null_action); keys.len()];
    let actions = NSDictionary::from_slices(&key_refs, &value_refs);
    layer.setActions(Some(&actions));
    layer.setContentsGravity(&NSString::from_str("topLeft"));
    layer.setPresentsWithTransaction(true);
    layer.setOpaque(true);
    layer
}

fn extract_objc_string(object: &AnyObject) -> String {
    if let Some(attributed) = object.downcast_ref::<NSAttributedString>() {
        return attributed.string().to_string();
    }
    if let Some(plain) = object.downcast_ref::<NSString>() {
        return plain.to_string();
    }
    String::new()
}

pub fn copy_to_clipboard(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    // SAFETY: `NSPasteboardTypeString` is a process-global constant of the AppKit framework.
    let kind = unsafe { NSPasteboardTypeString };
    pasteboard.setString_forType(&NSString::from_str(text), kind);
}

fn pasteboard_text(pasteboard: &NSPasteboard) -> Option<String> {
    // SAFETY: `NSPasteboardTypeString` is a process-global constant of the AppKit framework.
    let kind = unsafe { NSPasteboardTypeString };
    pasteboard.stringForType(kind).map(|text| text.to_string())
}

fn pasteboard_files(pasteboard: &NSPasteboard) -> Vec<String> {
    // SAFETY: `NSPasteboardTypeFileURL` is a process-global constant of the AppKit framework.
    let kind = unsafe { NSPasteboardTypeFileURL };
    pasteboard
        .pasteboardItems()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let url = item.stringForType(kind)?;
                    NSURL::URLWithString(&url)?.path()
                })
                .map(|path| path.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn pasteboard_png(pasteboard: &NSPasteboard) -> Option<Vec<u8>> {
    // SAFETY: both pasteboard types are process-global constants of the AppKit framework.
    let (png, tiff) = unsafe { (NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
    if let Some(data) = pasteboard.dataForType(png) {
        return Some(data.to_vec());
    }
    let tiff_data = pasteboard.dataForType(tiff)?;
    let image = NSBitmapImageRep::imageRepWithData(&tiff_data)?;
    // SAFETY: an empty dictionary holds no value of a wrong type.
    let encoded = unsafe {
        image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(encoded.to_vec())
}

fn modifiers_from_flags(flags: NSEventModifierFlags) -> KeyModifiers {
    KeyModifiers {
        shift: flags.contains(NSEventModifierFlags::Shift),
        control: flags.contains(NSEventModifierFlags::Control),
        option: flags.contains(NSEventModifierFlags::Option),
        command: flags.contains(NSEventModifierFlags::Command),
        caps_lock: flags.contains(NSEventModifierFlags::CapsLock),
    }
}

fn pointer_button_from_number(number: isize) -> PointerButton {
    match number {
        0 => PointerButton::Left,
        1 => PointerButton::Right,
        2 => PointerButton::Middle,
        other => PointerButton::Other(other),
    }
}

fn key_event_from_ns_event(
    event: &NSEvent,
    committed_text: Option<String>,
    command_selector: Option<String>,
) -> KeyEvent {
    KeyEvent {
        key_code: event.keyCode(),
        modifiers: modifiers_from_flags(event.modifierFlags()),
        characters: event.characters().map(|s| s.to_string()),
        characters_ignoring_modifiers: event.charactersIgnoringModifiers().map(|s| s.to_string()),
        is_repeat: event.isARepeat(),
        committed_text,
        command_selector,
    }
}

#[cfg(test)]
#[path = "paste_tests.rs"]
pub(crate) mod paste_tests;
