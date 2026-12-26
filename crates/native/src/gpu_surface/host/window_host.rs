#![deny(clippy::undocumented_unsafe_blocks)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use gpu_terminal_host::mac_keys::ReservedKeys;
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
    CursorRect, InputSink, Rgba, SurfaceError, SurfaceMetrics, SurfaceRect, sanitize_scale,
};

fn is_kind_of(view: &NSView, class_name: &std::ffi::CStr) -> bool {
    let Some(class) = AnyClass::get(class_name) else {
        return false;
    };
    // SAFETY: `isKindOfClass:` is an NSObject selector; `class` is a valid Obj-C class.
    unsafe { msg_send![view, isKindOfClass: class] }
}

pub(super) fn find_wk_webview(content: &NSView) -> Option<Retained<NSView>> {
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

fn has_non_empty_rect(rect: SurfaceRect) -> bool {
    rect.width.is_finite() && rect.height.is_finite() && rect.width > 0.0 && rect.height > 0.0
}

/// Puts `view` where the Terminal is composited: under the webview, else over the vibrancy.
fn insert_view(content: &NSView, webview: Option<&NSView>, view: &NSView) {
    if let Some(wk) = webview {
        content.addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Below, Some(wk));
    } else if let Some(vev) = find_topmost_visual_effect(content) {
        content.addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Above, Some(&vev));
    } else {
        content.addSubview(view);
    }
}

pub struct GpuSurfaceHost {
    view: Retained<GpuSurfaceView>,
    /// A hidden view leaves the view tree, so the window's content view is kept here.
    content: Retained<NSView>,
    last_rect: Cell<SurfaceRect>,
    _mtm: MainThreadMarker,
}

impl GpuSurfaceHost {
    pub(crate) fn attach_to_window(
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

        insert_view(&content, target_webview.as_deref(), &view);

        view.ivars().scale.set(sanitize_scale(dpr));
        let host = Self {
            view,
            content,
            last_rect: Cell::new(rect),
            _mtm: mtm,
        };
        host.set_rect(rect, dpr, has_non_empty_rect(rect))?;
        Ok(host)
    }

    pub(crate) fn set_rect(
        &self,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
    ) -> Result<(), SurfaceError> {
        self.sync_rect_with_callback(rect, dpr, visible, || ())
    }

    pub(crate) fn sync_rect_with_callback<T>(
        &self,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
        on_resize: impl FnOnce() -> T,
    ) -> Result<T, SurfaceError> {
        let was_hidden = self.view.isHidden();
        let effective_visible = visible && has_non_empty_rect(rect);

        if effective_visible {
            let promote = was_hidden || self.view.is_first_responder();
            self.ensure_z_order(promote);
        }

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let (effective_scale, px_w, px_h) =
            self.apply_rect_in_transaction(rect, dpr, effective_visible);
        let result = on_resize();
        self.restore_metal_layer_properties(effective_visible, effective_scale, px_w, px_h);
        CATransaction::commit();

        if !effective_visible {
            self.leave_view_tree();
        }
        Ok(result)
    }

    pub(crate) fn resync_for_window(
        &self,
        scale_override: Option<f64>,
    ) -> Result<SurfaceMetrics, SurfaceError> {
        let visible = !self.view.isHidden();
        let rect = self.last_rect.get();
        let scale = match scale_override {
            Some(s) if s.is_finite() && s > 0.0 => sanitize_scale(s),
            _ => self.view.ivars().scale.get(),
        };
        self.set_rect(rect, scale, visible)?;
        Ok(self.metrics())
    }

    fn restore_metal_layer_properties(
        &self,
        effective_visible: bool,
        effective_scale: f64,
        px_w: f64,
        px_h: f64,
    ) {
        let desired = self.view.ivars().opaque.get();
        let metal = &self.view.ivars().metal_layer;
        if metal.isOpaque() != desired {
            metal.setOpaque(desired);
        }
        if (metal.contentsScale() - effective_scale).abs() >= f64::EPSILON {
            metal.setContentsScale(effective_scale);
        }
        if effective_visible && px_w > 0.0 && px_h > 0.0 {
            let cur = metal.drawableSize();
            if (cur.width - px_w).abs() >= 0.5 || (cur.height - px_h).abs() >= 0.5 {
                metal.setDrawableSize(NSSize::new(px_w, px_h));
            }
        }
    }

    /// A `CAMetalLayer` gives up its last shown drawable only while it is off screen.
    fn leave_view_tree(&self) {
        self.view.restore_webview_focus();
        self.view.removeFromSuperview();
        CATransaction::flush();
    }

    fn compute_frame_in_parent(&self, parent: &NSView, rect: SurfaceRect) -> NSRect {
        let webview = self
            .view
            .ivars()
            .webview
            .borrow()
            .as_ref()
            .and_then(Weak::load)
            .or_else(|| find_wk_webview(parent));
        if let Some(wk) = webview
            && wk.isDescendantOf(parent)
        {
            let wk_bounds = wk.bounds();
            if wk_bounds.size.width > 0.0 && wk_bounds.size.height > 0.0 {
                let (lx, ly, lw, lh) = rect.to_appkit_rect(wk_bounds.size.height, wk.isFlipped());
                let local = NSRect::new(NSPoint::new(lx, ly), NSSize::new(lw, lh));
                return wk.convertRect_toView(local, Some(parent));
            }
        }
        let parent_bounds = parent.bounds();
        let (x, y, width, height) =
            rect.to_appkit_rect(parent_bounds.size.height, parent.isFlipped());
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    fn apply_rect_in_transaction(
        &self,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
    ) -> (f64, f64, f64) {
        let frame = self.compute_frame_in_parent(&self.content, rect);
        let effective_visible = visible && frame.size.width > 0.0 && frame.size.height > 0.0;
        let fallback_scale = self
            .content
            .window()
            .map(|window| window.backingScaleFactor())
            .unwrap_or(1.0);
        let effective_scale = if dpr.is_finite() && dpr > 0.0 {
            sanitize_scale(dpr)
        } else {
            sanitize_scale(fallback_scale)
        };
        let (px_w, px_h) = rect.drawable_size(effective_scale);

        self.view.setFrame(frame);
        self.view.setHidden(!effective_visible);

        let metal = &self.view.ivars().metal_layer;
        if (metal.contentsScale() - effective_scale).abs() >= f64::EPSILON {
            metal.setContentsScale(effective_scale);
        }
        if effective_visible && px_w > 0.0 && px_h > 0.0 {
            let cur = metal.drawableSize();
            if (cur.width - px_w).abs() >= 0.5 || (cur.height - px_h).abs() >= 0.5 {
                metal.setDrawableSize(NSSize::new(px_w, px_h));
            }
        }

        self.last_rect.set(rect);
        self.view.ivars().scale.set(effective_scale);
        (effective_scale, px_w, px_h)
    }

    pub fn with_layer_transaction<T>(f: impl FnOnce() -> T) -> T {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let out = f();
        CATransaction::commit();
        CATransaction::flush();
        out
    }

    pub fn sync_webview_rect_with_transaction<R, F, T>(
        webview: &tauri::WebviewWindow<R>,
        terminal_id: String,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
        on_resize: F,
    ) -> Result<T, SurfaceError>
    where
        R: tauri::Runtime,
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        run_on_main_sync(webview, move |_mtm| {
            let effective_visible = visible && has_non_empty_rect(rect);
            SURFACES.with(|surfaces| {
                let map = surfaces.borrow();
                let host = map
                    .get(&terminal_id)
                    .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
                if effective_visible {
                    let promote = host.view.isHidden() || host.view.is_first_responder();
                    host.ensure_z_order(promote);
                }
                Ok::<_, SurfaceError>(())
            })?;

            CATransaction::begin();
            CATransaction::setDisableActions(true);
            let layer_props = SURFACES.with(|surfaces| {
                surfaces
                    .borrow()
                    .get(&terminal_id)
                    .map(|host| host.apply_rect_in_transaction(rect, dpr, effective_visible))
            });
            let result = on_resize();
            if let Some((effective_scale, px_w, px_h)) = layer_props {
                SURFACES.with(|surfaces| {
                    if let Some(host) = surfaces.borrow().get(&terminal_id) {
                        host.restore_metal_layer_properties(
                            effective_visible,
                            effective_scale,
                            px_w,
                            px_h,
                        );
                    }
                });
            }
            CATransaction::commit();

            if !effective_visible {
                SURFACES.with(|surfaces| {
                    if let Some(host) = surfaces.borrow().get(&terminal_id) {
                        host.leave_view_tree();
                    }
                });
            }

            Ok(result)
        })
    }

    pub(crate) fn set_background(&self, bg: Rgba) {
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

    #[cfg(test)]
    pub(crate) fn set_cursor_rect(&self, cursor: CursorRect) {
        let mut slot = self
            .view
            .ivars()
            .cursor_rect
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = cursor;
    }

    pub(crate) fn set_reserved_keys(&self, keys: ReservedKeys) {
        *self.view.ivars().reserved_keys.borrow_mut() = keys;
    }

    pub(crate) fn set_focused(&self, focused: bool) -> Result<bool, SurfaceError> {
        let window = self.content.window().ok_or(SurfaceError::MissingWindow)?;
        if focused {
            if self.view.isHidden() {
                return Ok(false);
            }
            self.ensure_z_order(true);
            Ok(window.makeFirstResponder(Some(&self.view)))
        } else {
            self.view.restore_webview_focus();
            Ok(false)
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn is_focused(&self) -> bool {
        self.view.is_first_responder()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn ns_view_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view).cast::<c_void>()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn metal_layer_ptr(&self) -> NonNull<c_void> {
        NonNull::from(&*self.view.ivars().metal_layer).cast::<c_void>()
    }

    pub(crate) fn create_wgpu_surface(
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

    pub(crate) fn metrics(&self) -> SurfaceMetrics {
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

    pub(crate) fn detach(&self) {
        self.view.restore_webview_focus();
        self.view.removeFromSuperview();
    }

    fn ensure_z_order(&self, raise_above_siblings: bool) {
        let parent = &*self.content;
        // SAFETY: `superview` is read on the main thread while `self.view` is live.
        if unsafe { self.view.superview() }.is_none() {
            let webview = self
                .view
                .ivars()
                .webview
                .borrow()
                .as_ref()
                .and_then(Weak::load)
                .or_else(|| find_wk_webview(parent));
            insert_view(parent, webview.as_deref(), &self.view);
        }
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
        let vev_idx = find_topmost_visual_effect(parent).and_then(|vev| {
            subviews
                .iter()
                .position(|sub| std::ptr::eq(Retained::as_ptr(&sub), Retained::as_ptr(&vev)))
        });
        if let (Some(si), Some(wi)) = (self_idx, wk_idx) {
            let below_vibrancy = vev_idx.is_some_and(|vi| vi < wi && si < vi);
            let needs_reorder = if raise_above_siblings {
                si + 1 != wi || below_vibrancy
            } else {
                si > wi || below_vibrancy
            };
            if needs_reorder {
                parent.addSubview_positioned_relativeTo(
                    &self.view,
                    NSWindowOrderingMode::Below,
                    Some(&wk),
                );
            }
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

fn cursor_slots() -> &'static Mutex<HashMap<String, Arc<Mutex<CursorRect>>>> {
    static SLOTS: OnceLock<Mutex<HashMap<String, Arc<Mutex<CursorRect>>>>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_cursor_slot(terminal_id: &str, slot: Arc<Mutex<CursorRect>>) {
    cursor_slots()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(terminal_id.to_owned(), slot);
}

fn unregister_cursor_slot(terminal_id: &str) {
    cursor_slots()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(terminal_id);
}

pub(crate) fn update_cursor_slot(
    terminal_id: &str,
    cursor: CursorRect,
) -> Result<(), SurfaceError> {
    let slot = cursor_slots()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(terminal_id)
        .cloned()
        .ok_or_else(|| SurfaceError::NotFound(terminal_id.to_owned()))?;
    let mut guard = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = cursor;
    Ok(())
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
                register_cursor_slot(&terminal_id, Arc::clone(&host.view.ivars().cursor_rect));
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

pub fn recreate_webview_wgpu_surface<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
) -> Result<(SurfaceMetrics, wgpu::Instance, wgpu::Surface<'static>), SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            let (instance, surface) = host.create_wgpu_surface()?;
            Ok((host.metrics(), instance, surface))
        })
    })
}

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

pub fn set_webview_surface_cursor<R: tauri::Runtime>(
    _webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    cursor: CursorRect,
) -> Result<(), SurfaceError> {
    update_cursor_slot(&terminal_id, cursor)
}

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

pub fn set_webview_surface_reserved_keys<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
    keys: ReservedKeys,
) -> Result<(), SurfaceError> {
    run_on_main_sync(webview, move |_mtm| {
        SURFACES.with(|surfaces| {
            let map = surfaces.borrow();
            let host = map
                .get(&terminal_id)
                .ok_or_else(|| SurfaceError::NotFound(terminal_id.clone()))?;
            host.set_reserved_keys(keys);
            Ok(())
        })
    })
}

pub fn detach_webview_surface<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    terminal_id: String,
) -> Result<bool, SurfaceError> {
    unregister_cursor_slot(&terminal_id);
    run_on_main_sync(webview, move |_mtm| {
        Ok(SURFACES.with(|surfaces| surfaces.borrow_mut().remove(&terminal_id).is_some()))
    })
}

fn resync_window_ptr(
    target_window: *const c_void,
    scale_override: Option<f64>,
) -> Result<Vec<(String, SurfaceMetrics)>, SurfaceError> {
    if target_window.is_null() {
        return Err(SurfaceError::InvalidHandle);
    }
    SURFACES.with(|surfaces| {
        let map = surfaces.borrow();
        let mut results = Vec::new();
        for (terminal_id, host) in map.iter() {
            let belongs = host.content.window().is_some_and(|window| {
                std::ptr::eq(Retained::as_ptr(&window).cast::<c_void>(), target_window)
            });
            if !belongs {
                continue;
            }
            let metrics = host.resync_for_window(scale_override)?;
            results.push((terminal_id.clone(), metrics));
        }
        Ok(results)
    })
}

pub fn resync_webview_window_surfaces<R: tauri::Runtime>(
    webview: &tauri::WebviewWindow<R>,
    scale_override: Option<f64>,
) -> Result<Vec<(String, SurfaceMetrics)>, SurfaceError> {
    let handle = webview.clone();
    run_on_main_sync(webview, move |_mtm| {
        let target_window = handle
            .ns_window()
            .map_err(|error| SurfaceError::Tauri(error.to_string()))?;
        resync_window_ptr(target_window, scale_override)
    })
}

#[cfg(test)]
#[path = "window_host_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "focus_tests.rs"]
pub(crate) mod focus_tests;

#[cfg(test)]
#[path = "opacity_tests.rs"]
pub(crate) mod opacity_tests;

#[cfg(test)]
#[path = "release_tests.rs"]
pub(crate) mod release_tests;
