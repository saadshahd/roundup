use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpu_terminal_host::contract::SurfaceRect;
use gpu_terminal_host::mac_keys::EditingKey;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSEvent, NSEventModifierFlags, NSResponder, NSTextInputClient, NSView, NSWindowOrderingMode,
};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRange, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, CAMetalLayer, CATransaction};
use tauri::{Runtime, Webview};

use crate::Error;
use crate::gpu_surface::{
    Chord, Chords, Composition, CursorCell, Focus, Grid, KeyRoute, Layout, Responder, SurfaceEvent,
    command_bytes, cursor_rect, route_key,
};

const NOT_FOUND: usize = usize::MAX >> 1;

struct State {
    composition: RefCell<Composition>,
    focus: RefCell<Focus>,
    layout: RefCell<Option<Layout>>,
    cursor: Cell<Option<(Grid, CursorCell)>>,
    chords: Chords,
    layer: Retained<CAMetalLayer>,
    webview: Weak<NSView>,
    sink: Box<dyn Fn(SurfaceEvent)>,
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    struct GpuSurfaceView;

    impl GpuSurfaceView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            (self.ivars().sink)(SurfaceEvent::Focus(true));
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            (self.ivars().sink)(SurfaceEvent::Focus(false));
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let state = self.ivars();
            let flags = event.modifierFlags();
            let key = event
                .charactersIgnoringModifiers()
                .and_then(|text| text.to_string().to_lowercase().chars().next())
                .unwrap_or('\0');
            let press = Chord {
                key,
                meta: flags.contains(NSEventModifierFlags::Command),
                ctrl: flags.contains(NSEventModifierFlags::Control),
                alt: flags.contains(NSEventModifierFlags::Option),
                shift: flags.contains(NSEventModifierFlags::Shift),
            };
            let editing = match event.keyCode() {
                51 => Some(EditingKey::Backspace),
                123 => Some(EditingKey::ArrowLeft),
                124 => Some(EditingKey::ArrowRight),
                36 => Some(EditingKey::Enter),
                _ => None,
            };
            let composing = state.composition.borrow().is_marked();
            match route_key(&state.chords, press, editing, composing) {
                KeyRoute::App => {
                    if let Some(webview) = state.webview.load() {
                        webview.performKeyEquivalent(event);
                    }
                }
                KeyRoute::Pty(bytes) => (state.sink)(SurfaceEvent::Bytes(bytes)),
                KeyRoute::Text => self.interpretKeyEvents(&NSArray::from_slice(&[event])),
            }
        }
    }

    unsafe impl NSTextInputClient for GpuSurfaceView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, _replacement: NSRange) {
            let state = self.ivars();
            let text = state.composition.borrow_mut().commit(&plain(string));
            (state.sink)(SurfaceEvent::Text(text));
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, selector: Sel) {
            let bytes = selector.name().to_str().ok().and_then(command_bytes);
            if let Some(bytes) = bytes {
                (self.ivars().sink)(SurfaceEvent::Bytes(bytes));
            }
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, _selected: NSRange, _replacement: NSRange) {
            self.ivars().composition.borrow_mut().set_marked(&plain(string));
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            self.ivars().composition.borrow_mut().unmark();
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            NSRange::new(NOT_FOUND, 0)
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            let composition = self.ivars().composition.borrow();
            if composition.is_marked() {
                NSRange::new(0, composition.marked_len())
            } else {
                NSRange::new(NOT_FOUND, 0)
            }
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            self.ivars().composition.borrow().is_marked()
        }

        #[unsafe(method(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring(
            &self,
            _range: NSRange,
            _actual: *mut NSRange,
        ) -> *mut AnyObject {
            std::ptr::null_mut()
        }

        #[unsafe(method(validAttributesForMarkedText))]
        fn valid_attributes(&self) -> *mut AnyObject {
            std::ptr::null_mut()
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _range: NSRange, _actual: *mut NSRange) -> NSRect {
            let Some((grid, cell)) = self.ivars().cursor.get() else {
                return NSRect::ZERO;
            };
            let rect = cursor_rect(grid, cell, self.bounds().size.height);
            let local = NSRect::new(
                NSPoint::new(rect.x, rect.y),
                NSSize::new(rect.width, rect.height),
            );
            let in_window = self.convertRect_toView(local, None);
            self.window()
                .map_or(in_window, |window| window.convertRectToScreen(in_window))
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index(&self, _point: NSPoint) -> usize {
            NOT_FOUND
        }
    }
);

fn plain(string: &AnyObject) -> String {
    let text: Retained<NSString> = unsafe {
        let attributed: bool = msg_send![string, respondsToSelector: objc2::sel!(string)];
        if attributed {
            msg_send![string, string]
        } else {
            msg_send![string, description]
        }
    };
    text.to_string()
}

impl GpuSurfaceView {
    fn create(
        mtm: MainThreadMarker,
        webview: &Retained<NSView>,
        sink: Box<dyn Fn(SurfaceEvent)>,
    ) -> Retained<Self> {
        let layer = CAMetalLayer::new();
        let this = mtm.alloc::<Self>().set_ivars(State {
            composition: RefCell::new(Composition::default()),
            focus: RefCell::new(Focus::default()),
            layout: RefCell::new(None),
            cursor: Cell::new(None),
            chords: Chords::default(),
            layer: layer.clone(),
            webview: Weak::from_retained(webview),
            sink,
        });
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        let base: &CALayer = &layer;
        view.setLayer(Some(base));
        view.setWantsLayer(true);
        view
    }

    fn return_focus_to_webview(&self) {
        self.ivars().focus.borrow_mut().hide();
        let (Some(window), Some(webview)) = (self.window(), self.ivars().webview.load()) else {
            return;
        };
        let me: &NSResponder = self;
        let ours = window
            .firstResponder()
            .is_some_and(|current| std::ptr::eq(&*current, me));
        if ours {
            let responder: &NSResponder = &webview;
            window.makeFirstResponder(Some(responder));
        }
    }

    fn apply_layout(&self, pane: SurfaceRect, scale: f64) {
        let parent_height = unsafe { self.superview() }
            .map_or(pane.y + pane.height, |parent| parent.bounds().size.height);
        let frame = NSRect::new(
            NSPoint::new(pane.x, parent_height - pane.y - pane.height),
            NSSize::new(pane.width, pane.height),
        );
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.setFrame(frame);
        let layer = &self.ivars().layer;
        layer.setContentsScale(scale);
        layer.setDrawableSize(NSSize::new(pane.width * scale, pane.height * scale));
        CATransaction::commit();
    }
}

thread_local! {
    static SURFACES: RefCell<HashMap<String, Retained<GpuSurfaceView>>> = RefCell::new(HashMap::new());
}

fn on_main<R: Runtime>(
    webview: &Webview<R>,
    operation: impl FnOnce(MainThreadMarker, &Retained<NSView>) + Send + 'static,
) -> Result<(), Error> {
    webview.with_webview(move |platform| {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(web) = (unsafe { Retained::retain(platform.inner().cast::<NSView>()) }) else {
            return;
        };
        operation(mtm, &web);
    })?;
    Ok(())
}

fn on_surface<R: Runtime>(
    webview: &Webview<R>,
    operation: impl FnOnce(&Retained<GpuSurfaceView>) + Send + 'static,
) -> Result<(), Error> {
    let label = webview.label().to_owned();
    on_main(webview, move |_, _| {
        let surface = SURFACES.with_borrow(|surfaces| surfaces.get(&label).cloned());
        if let Some(surface) = surface {
            operation(&surface);
        }
    })
}

pub fn attach<R: Runtime>(
    webview: &Webview<R>,
    sink: impl Fn(SurfaceEvent) + Send + 'static,
) -> Result<(), Error> {
    let label = webview.label().to_owned();
    on_main(webview, move |mtm, web| {
        let Some(parent) = (unsafe { web.superview() }) else {
            log::warn!(target: "roundup::shell", "gpu surface: the webview has no superview");
            return;
        };
        let transparent = NSNumber::numberWithBool(false);
        unsafe {
            let _: () = msg_send![&**web, setValue: &*transparent, forKey: &*NSString::from_str("drawsBackground")];
        }
        let view = GpuSurfaceView::create(mtm, web, Box::new(sink));
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(web));
        SURFACES.with_borrow_mut(|surfaces| surfaces.insert(label, view));
    })
}

pub fn set_layout<R: Runtime>(
    webview: &Webview<R>,
    pane: SurfaceRect,
    controls: Vec<SurfaceRect>,
    scale: f64,
) -> Result<(), Error> {
    on_surface(webview, move |view| {
        view.apply_layout(pane, scale);
        *view.ivars().layout.borrow_mut() = Some(Layout { pane, controls });
    })
}

pub fn set_cursor<R: Runtime>(
    webview: &Webview<R>,
    grid: Grid,
    cursor: CursorCell,
) -> Result<(), Error> {
    on_surface(webview, move |view| {
        view.ivars().cursor.set(Some((grid, cursor)))
    })
}

pub fn pointer_down<R: Runtime>(webview: &Webview<R>, x: f64, y: f64) -> Result<(), Error> {
    on_surface(webview, move |view| {
        let state = view.ivars();
        let Some(layout) = state.layout.borrow().clone() else {
            return;
        };
        let target = state.focus.borrow_mut().pointer_down(&layout, x, y);
        match (target, view.window(), state.webview.load()) {
            (Responder::Surface, Some(window), _) => {
                let responder: &NSResponder = view;
                window.makeFirstResponder(Some(responder));
            }
            (Responder::WebView, Some(window), Some(web)) => {
                let responder: &NSResponder = &web;
                window.makeFirstResponder(Some(responder));
            }
            _ => {}
        }
    })
}

pub fn set_hidden<R: Runtime>(webview: &Webview<R>, hidden: bool) -> Result<(), Error> {
    on_surface(webview, move |view| {
        if hidden {
            view.return_focus_to_webview();
        }
        view.setHidden(hidden);
    })
}

pub fn detach<R: Runtime>(webview: &Webview<R>) -> Result<(), Error> {
    let label = webview.label().to_owned();
    on_surface(webview, move |view| {
        view.return_focus_to_webview();
        view.removeFromSuperview();
        SURFACES.with_borrow_mut(|surfaces| surfaces.remove(&label));
    })
}
