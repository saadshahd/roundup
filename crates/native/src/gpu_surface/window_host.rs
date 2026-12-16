//! macOS `NSWindow` compositing host, `CATransaction` geometry synchronization,
//! `raw-window-handle` 0.6 exposure, and main-thread Tauri surface registry.

#![deny(clippy::undocumented_unsafe_blocks)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc;

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyClass;
use objc2::{DefinedClass, MainThreadMarker, Message, msg_send};
use objc2_app_kit::{NSColor, NSView, NSWindow, NSWindowOrderingMode};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use objc2_quartz_core::CATransaction;
use raw_window_handle::{
    AppKitDisplayHandle, AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};

use super::ime_view::GpuSurfaceView;
use super::{
    CursorRect, InputSink, ReservedChord, Rgba, SurfaceError, SurfaceMetrics, SurfaceRect,
    sanitize_scale,
};

fn is_kind_of(view: &NSView, class_name: &std::ffi::CStr) -> bool {
    let Some(class) = AnyClass::get(class_name) else {
        return false;
    };
    // SAFETY: `isKindOfClass:` is an NSObject selector; `class` is a valid Obj-C class.
    unsafe { msg_send![view, isKindOfClass: class] }
}

fn find_wk_webview(content: &NSView) -> Option<Retained<NSView>> {
    content
        .subviews()
        .into_iter()
        .find(|subview| is_kind_of(subview, c"WKWebView"))
}

fn find_topmost_visual_effect(content: &NSView) -> Option<Retained<NSView>> {
    content
        .subviews()
        .into_iter()
        .filter(|subview| is_kind_of(subview, c"NSVisualEffectView"))
        .last()
}

/// Main-thread owner of one `CAMetalLayer`-backed `NSView` composited beneath `WKWebView`.
///
/// Implements `raw-window-handle` 0.6 (`HasWindowHandle` + `HasDisplayHandle`) and exposes
/// `metal_layer_ptr()` so `wgpu` (P3) can create a `wgpu::Surface` via either AppKit view or
/// `CoreAnimationLayer`.
pub struct GpuSurfaceHost {
    view: Retained<GpuSurfaceView>,
    last_rect: Cell<SurfaceRect>,
    last_scale: Cell<f64>,
    _mtm: MainThreadMarker,
}

impl GpuSurfaceHost {
    /// Attach a new Metal-backed surface view into `window.contentView()` positioned directly
    /// **below** `WKWebView` (and above `NSVisualEffectView` when present).
    pub fn attach_to_window(
        window: &NSWindow,
        webview: Option<&NSView>,
        rect: SurfaceRect,
        dpr: f64,
        on_input: Option<InputSink>,
        mtm: MainThreadMarker,
    ) -> Result<Self, SurfaceError> {
        let content = window
            .contentView()
            .ok_or(SurfaceError::MissingContentView)?;
        let view = GpuSurfaceView::new(mtm, on_input);
        let target_webview = webview
            .map(Message::retain)
            .or_else(|| find_wk_webview(&content));

        *view.ivars().webview.borrow_mut() = target_webview.as_ref().map(Weak::from_retained);

        if let Some(ref wk) = target_webview {
            content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(wk));
        } else if let Some(vev) = find_topmost_visual_effect(&content) {
            content.addSubview_positioned_relativeTo(
                &view,
                NSWindowOrderingMode::Above,
                Some(&vev),
            );
        } else {
            content.addSubview(&view);
        }

        let host = Self {
            view,
            last_rect: Cell::new(rect),
            last_scale: Cell::new(sanitize_scale(dpr)),
            _mtm: mtm,
        };
        host.set_rect(rect, dpr, true)?;
        Ok(host)
    }

    /// Synchronize surface geometry and visibility in a single `CATransaction` with implicit
    /// animations disabled (`setDisableActions(YES)`).
    pub fn set_rect(&self, rect: SurfaceRect, dpr: f64, visible: bool) -> Result<(), SurfaceError> {
        // SAFETY: `superview` is read on the main thread while `self.view` is live.
        let parent = unsafe { self.view.superview() }.ok_or(SurfaceError::MissingWindow)?;
        let parent_bounds = parent.bounds();
        let (x, y, width, height) =
            rect.to_appkit_rect(parent_bounds.size.height, parent.isFlipped());
        let fallback_scale = self
            .view
            .window()
            .map(|window| window.backingScaleFactor())
            .unwrap_or(1.0);
        let effective_scale = if dpr.is_finite() && dpr > 0.0 {
            sanitize_scale(dpr)
        } else {
            sanitize_scale(fallback_scale)
        };
        let (px_w, px_h) = rect.drawable_size(effective_scale);

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.view
            .setFrame(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
        self.view.setHidden(!visible);

        let metal = &self.view.ivars().metal_layer;
        metal.setContentsScale(effective_scale);
        metal.setDrawableSize(NSSize::new(px_w, px_h));
        CATransaction::commit();

        if !visible {
            self.view.restore_webview_focus();
        }
        self.ensure_z_order(&parent);
        self.last_rect.set(rect);
        self.last_scale.set(effective_scale);
        Ok(())
    }

    /// Update layer opacity and fallback background color to match the active terminal theme.
    pub fn set_background(&self, bg: Rgba) {
        let opaque = bg.is_opaque();
        self.view.ivars().opaque.set(opaque);
        let (r, g, b, a) = bg.to_srgb_f64();
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, a);
        let cg_color = color.CGColor();

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let metal = &self.view.ivars().metal_layer;
        metal.setOpaque(opaque);
        // SAFETY: `setBackgroundColor:` retains the `CGColorRef` returned by `NSColor.CGColor`.
        unsafe {
            let _: () = msg_send![&**metal, setBackgroundColor: &*cg_color];
        }
        CATransaction::commit();
    }

    /// Update the surface-local cursor cell geometry used to position IME candidate popups.
    pub fn set_cursor_rect(&self, cursor: CursorRect) {
        self.view.ivars().cursor_rect.set(cursor);
    }

    /// Replace the set of webview-reserved chords (`registerKeys`) forwarded out of the view.
    pub fn set_reserved_chords(&self, chords: Vec<ReservedChord>) {
        *self.view.ivars().reserved_chords.borrow_mut() = chords;
    }

    /// Move `NSWindow.firstResponder` to the GPU surface (`focused = true`) or back to the
    /// host `WKWebView` (`focused = false`).
    pub fn set_focused(&self, focused: bool) -> Result<bool, SurfaceError> {
        let window = self.view.window().ok_or(SurfaceError::MissingWindow)?;
        if focused {
            if self.view.isHidden() {
                return Ok(false);
            }
            Ok(window.makeFirstResponder(Some(&self.view)))
        } else {
            self.view.restore_webview_focus();
            Ok(false)
        }
    }

    /// Whether this surface currently holds `NSWindow.firstResponder`.
    pub fn is_focused(&self) -> bool {
        self.view.is_first_responder()
    }

    /// Raw `NSView` pointer for `raw-window-handle` / `wgpu` integration.
    pub fn ns_view_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view).cast::<c_void>()
    }

    /// Raw `CAMetalLayer` pointer for `wgpu::SurfaceTargetUnsafe::CoreAnimationLayer`.
    pub fn metal_layer_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view.ivars().metal_layer).cast::<c_void>()
    }

    /// Create a Metal `wgpu::Instance` and `wgpu::Surface<'static>` targeting this host's
    /// `CAMetalLayer`. `wgpu-hal` retains the layer inside `Surface::from_layer`, so the returned
    /// surface remains valid independently of `GpuSurfaceHost`.
    pub fn create_wgpu_surface(
        &self,
    ) -> Result<(wgpu::Instance, wgpu::Surface<'static>), SurfaceError> {
        let instance = wgpu::Instance::default();
        let layer_ptr = self.metal_layer_ptr().as_ptr();
        // SAFETY: `self.view.ivars().metal_layer` is a live `CAMetalLayer` owned by `self.view`
        // on the main thread, and `wgpu-hal` retains it before returning the `wgpu::Surface`.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer_ptr))
        }
        .map_err(|error| SurfaceError::Tauri(format!("wgpu surface creation failed: {error}")))?;
        Ok((instance, surface))
    }

    /// Current geometry, drawable pixel dimensions, scale, visibility, and focus state.
    pub fn metrics(&self) -> SurfaceMetrics {
        let drawable = self.view.ivars().metal_layer.drawableSize();
        SurfaceMetrics {
            frame: self.last_rect.get(),
            drawable_width: drawable.width,
            drawable_height: drawable.height,
            scale: self.view.ivars().metal_layer.contentsScale(),
            visible: !self.view.isHidden(),
            focused: self.view.is_first_responder(),
        }
    }

    /// Detach the surface from its window, returning `firstResponder` to `WKWebView` first.
    pub fn detach(&self) {
        self.view.restore_webview_focus();
        self.view.removeFromSuperview();
    }

    fn ensure_z_order(&self, parent: &NSView) {
        let Some(wk) = self
            .view
            .ivars()
            .webview
            .borrow()
            .as_ref()
            .and_then(Weak::load)
            .or_else(|| find_wk_webview(parent))
        else {
            return;
        };
        let subviews = parent.subviews();
        let self_idx = subviews.iter().position(|sub| {
            std::ptr::eq(Retained::as_ptr(&sub), self.ns_view_ptr().as_ptr().cast())
        });
        let wk_idx = subviews
            .iter()
            .position(|sub| std::ptr::eq(Retained::as_ptr(&sub), Retained::as_ptr(&wk)));
        if let (Some(si), Some(wi)) = (self_idx, wk_idx)
            && si > wi
        {
            // Re-insert beneath WKWebView if vibrancy or subview updates reordered the stack.
            parent.addSubview_positioned_relativeTo(
                &self.view,
                NSWindowOrderingMode::Below,
                Some(&wk),
            );
        }
    }
}

impl Drop for GpuSurfaceHost {
    fn drop(&mut self) {
        self.detach();
    }
}

impl HasWindowHandle for GpuSurfaceHost {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = AppKitWindowHandle::new(self.ns_view_ptr());
        // SAFETY: `self.view` is retained for the entire lifetime of `self`.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(handle)) })
    }
}

impl HasDisplayHandle for GpuSurfaceHost {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        let handle = AppKitDisplayHandle::new();
        // SAFETY: `AppKitDisplayHandle` is a unit marker valid for the main thread's display.
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::AppKit(handle)) })
    }
}

thread_local! {
    static SURFACES: RefCell<HashMap<String, GpuSurfaceHost>> = RefCell::new(HashMap::new());
}

fn run_on_main_sync<R, F, T>(window: &tauri::WebviewWindow<R>, f: F) -> Result<T, SurfaceError>
where
    R: tauri::Runtime,
    F: FnOnce(MainThreadMarker) -> Result<T, SurfaceError> + Send + 'static,
    T: Send + 'static,
{
    if let Some(mtm) = MainThreadMarker::new() {
        return f(mtm);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    window
        .run_on_main_thread(move || {
            let result = match MainThreadMarker::new() {
                Some(mtm) => f(mtm),
                None => Err(SurfaceError::OffMainThread),
            };
            let _ = tx.send(result);
        })
        .map_err(|error| SurfaceError::Tauri(error.to_string()))?;
    rx.recv()
        .map_err(|error| SurfaceError::Tauri(error.to_string()))?
}

/// Attach (or replace) a native GPU surface keyed by `terminal_id` inside `webview`'s window.
pub fn attach_webview_surface<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
    on_input: Option<InputSink>,
) -> Result<SurfaceMetrics, SurfaceError> {
    let (metrics, _instance, _surface) =
        attach_webview_surface_with_wgpu(webview, terminal_id, rect, dpr, on_input)?;
    Ok(metrics)
}

/// Attach (or replace) a native GPU surface inside `webview`'s window and return a live Metal
/// `(wgpu::Instance, wgpu::Surface<'static>)` targeting its `CAMetalLayer`.
pub fn attach_webview_surface_with_wgpu<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
    on_input: Option<InputSink>,
) -> Result<(SurfaceMetrics, wgpu::Instance, wgpu::Surface<'static>), SurfaceError> {
    let handle = webview.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    webview
        .with_webview(move |platform| {
            let result = (|| {
                let mtm = MainThreadMarker::new().ok_or(SurfaceError::OffMainThread)?;
                let ns_window_ptr = handle
                    .ns_window()
                    .map_err(|error| SurfaceError::Tauri(error.to_string()))?;
                if ns_window_ptr.is_null() {
                    return Err(SurfaceError::InvalidHandle);
                }
                let raw_wk = platform.inner().cast::<NSView>();
                let wk_retained = if raw_wk.is_null() {
                    None
                } else {
                    // SAFETY: Tauri's `with_webview` supplies a live `WKWebView` (NSView subclass) on the main thread.
                    unsafe { Retained::retain(raw_wk) }
                };
                // SAFETY: `ns_window_ptr` was validated non-null and belongs to `handle` on the main thread.
                let window = unsafe { &*ns_window_ptr.cast::<NSWindow>() };
                let host = GpuSurfaceHost::attach_to_window(
                    window,
                    wk_retained.as_deref(),
                    rect,
                    dpr,
                    on_input,
                    mtm,
                )?;
                let metrics = host.metrics();
                let (instance, surface) = host.create_wgpu_surface()?;
                SURFACES.with(|surfaces| {
                    surfaces.borrow_mut().insert(terminal_id, host);
                });
                Ok((metrics, instance, surface))
            })();
            let _ = tx.send(result);
        })
        .map_err(|error| SurfaceError::Tauri(error.to_string()))?;
    rx.recv()
        .map_err(|error| SurfaceError::Tauri(error.to_string()))?
}

/// Update geometry and visibility of an attached native surface.
pub fn set_webview_surface_rect<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    rect: SurfaceRect,
    dpr: f64,
    visible: bool,
) -> Result<SurfaceMetrics, SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            host.set_rect(rect, dpr, visible)?;
            Ok(host.metrics())
        })
    })
}

/// Update background opacity/color of an attached native surface.
pub fn set_webview_surface_background<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    bg: Rgba,
) -> Result<(), SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            host.set_background(bg);
            Ok(())
        })
    })
}

/// Update cursor cell rect of an attached native surface for IME candidate placement.
pub fn set_webview_surface_cursor<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    cursor: CursorRect,
) -> Result<(), SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            host.set_cursor_rect(cursor);
            Ok(())
        })
    })
}

/// Move keyboard/IME focus to or from an attached native surface.
pub fn set_webview_surface_focus<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    focused: bool,
) -> Result<bool, SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            host.set_focused(focused)
        })
    })
}

/// Detach and release a native GPU surface if present.
pub fn detach_webview_surface<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
) -> Result<bool, SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        Ok(SURFACES.with(|surfaces| surfaces.borrow_mut().remove(&terminal_id).is_some()))
    })
}

/// Borrow an attached `GpuSurfaceHost` on the main thread (Wave 2 hook for P3 `wgpu::Surface`).
pub fn with_surface_host<T>(
    terminal_id: &str,
    f: impl FnOnce(&GpuSurfaceHost) -> T,
) -> Result<T, SurfaceError> {
    if MainThreadMarker::new().is_none() {
        return Err(SurfaceError::OffMainThread);
    }
    SURFACES.with(|surfaces| {
        let map = surfaces.borrow();
        let host = map
            .get(terminal_id)
            .ok_or_else(|| SurfaceError::NotFound(terminal_id.to_owned()))?;
        Ok(f(host))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Arc, Mutex};

    use std::cell::Cell;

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

    fn test_window(mtm: MainThreadMarker, width: f64, height: f64) -> Retained<NSWindow> {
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

        // Stand-in for WKWebView positioned above vibrancy.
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

        // Frame-exact AppKit flip: y = 700 - (40 + 620) = 40.
        let frame = host.view.frame();
        assert_eq!(frame.origin.x, 220.0);
        assert_eq!(frame.origin.y, 40.0);
        assert_eq!(frame.size.width, 760.0);
        assert_eq!(frame.size.height, 620.0);

        // CAMetalLayer drawable size matches Retina 2x.
        let metrics = host.metrics();
        assert_eq!(metrics.scale, 2.0);
        assert_eq!(metrics.drawable_width, 1520.0);
        assert_eq!(metrics.drawable_height, 1240.0);
        assert!(metrics.visible);

        // Raw window handle points to our NSView.
        let raw = match host.window_handle() {
            Ok(h) => h.as_raw(),
            Err(err) => unreachable!("window_handle failed: {err}"),
        };
        match raw {
            RawWindowHandle::AppKit(appkit) => assert_eq!(appkit.ns_view, host.ns_view_ptr()),
            other => unreachable!("expected AppKit handle, got {other:?}"),
        }

        // Raw layer pointer matches the view's actual backing CALayer (CAMetalLayer).
        let backing_layer = match host.view.layer() {
            Some(layer) => layer,
            None => unreachable!("wantsLayer=YES view always has a backing CAMetalLayer"),
        };
        assert!(std::ptr::eq(
            Retained::as_ptr(&backing_layer).cast::<c_void>(),
            host.metal_layer_ptr().as_ptr()
        ));

        // Creating a Metal wgpu::Surface directly from the CAMetalLayer succeeds.
        assert!(
            host.create_wgpu_surface().is_ok(),
            "CAMetalLayer must produce a live wgpu::Surface"
        );

        // Theme background opacity switches isOpaque and layer.opaque.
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
    }

    /// GT4: every key the terminal owns reaches the sink, Option skips IME composition, and an
    /// app chord is handed to the webview's own key handling before the menu.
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
            SurfaceRect { x: 0.0, y: 0.0, width: 600.0, height: 400.0 },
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
        let only_key = |recorded: Vec<SurfaceInputEvent>| match recorded.into_iter().find_map(|ev| match ev {
            SurfaceInputEvent::KeyDown(key) => Some(key),
            _ => None,
        }) {
            Some(key) => key,
            None => unreachable!("expected one KeyDown"),
        };

        // Special keys keep their AppKit key code, so the engine's KeyEncoder maps them.
        for (code, chars) in [(51_u16, "\u{7f}"), (36, "\r"), (53, "\u{1b}"), (48, "\t"), (123, "\u{f702}")] {
            assert_eq!(
                only_key(key_down(code, NSEventModifierFlags::empty(), chars, chars)).key_code,
                code
            );
        }

        // Option is Alt, never a dead key: the composed character is not committed.
        let opt_b = only_key(key_down(11, NSEventModifierFlags::Option, "∫", "b"));
        assert_eq!(opt_b.committed_text, None);
        assert_eq!(opt_b.characters_ignoring_modifiers.as_deref(), Some("b"));

        // A Mac editing chord stays in the terminal and is consumed by the view.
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
        assert!(matches!(cmd_backspace.as_slice(), [SurfaceInputEvent::KeyDown(_)]));

        // An app chord reaches the webview's real key handling: Cmd+K is not consumed by the view.
        let cmd_k = make_key_event(
            window.windowNumber(),
            NSEventModifierFlags::Command,
            "k",
            "k",
            40,
        );
        assert!(host.view.performKeyEquivalent(&cmd_k));
        assert_eq!(webview.ivars().chords.get(), 1);
        assert!(matches!(take().as_slice(), [SurfaceInputEvent::AppChord(_)]));
    }

    fn take_with<T>(events: &Arc<Mutex<Vec<SurfaceInputEvent>>>, run: impl FnOnce() -> T) -> Vec<SurfaceInputEvent> {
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

        // Focusing the surface behind fake_webview makes it firstResponder.
        let focused = match host.set_focused(true) {
            Ok(f) => f,
            Err(err) => unreachable!("set_focused(true) failed: {err}"),
        };
        assert!(focused);
        assert!(host.is_focused());

        // Cursor rect maps local top-left CSS to screen coordinates for IME popup placement.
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

        // Simulate CJK IME composition (setMarkedText with NSAttributedString -> insertText).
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

        // Starting a second composition and then hiding the view must discard marked text
        // and return firstResponder away from GpuSurfaceView.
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

        // App chords (Cmd+K) route out and return false; Mac editing keys (Cmd+Left) stay in.
        let cmd_k = make_key_event(
            window.windowNumber(),
            NSEventModifierFlags::Command,
            "k",
            "k",
            40,
        );
        assert!(
            !host.view.performKeyEquivalent(&cmd_k),
            "Cmd+K must yield to NSMenu / registerKeys"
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

        // Hiding the surface restores firstResponder away from GpuSurfaceView and clears IME.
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
}
