//! macOS `CAMetalLayer`-backed `NSView` surface host composited beneath Tauri's transparent
//! `WKWebView`, with `raw-window-handle` 0.6 exposure, `CATransaction`-synchronized geometry,
//! and an `NSTextInputClient` IME + input bridge.
//!
//! # Compositing and event-routing architecture
//!
//! 1. **Layer stack inside `NSWindow.contentView`** (bottom to top):
//!    - `NSVisualEffectView` (when vibrancy is active via `window.set_effects`)
//!    - `GpuSurfaceView` (`NSView` backed by `CAMetalLayer`, inserted `NSWindowBelow` `WKWebView`)
//!    - `WKWebView` (`drawsBackground = NO` via `tauri.conf.json` `"transparent": true`)
//!
//!    Because `WKWebView` stays above `GpuSurfaceView`, all HTML/SolidJS surfaces
//!    (`PlayMarks`, `WaitingCard`, `Find`, `StoppedBar`, dialogs, drawers, toasts) composite
//!    natively over the Metal terminal surface with zero hit-test region masks.
//! 2. **Pointer vs keyboard/IME split**:
//!    - Pointer/mouse/scroll hit-testing lands in `WKWebView` first so interactive HTML controls
//!      receive clicks with full fidelity; clicks on the transparent terminal region call
//!      `gpu_terminal_focus(id, true)` to make `GpuSurfaceView` the window's `firstResponder`.
//!    - In AppKit, `NSWindow.firstResponder` is independent of view z-order. Once
//!      `GpuSurfaceView` is `firstResponder`, all `keyDown:`, `keyUp:`, `flagsChanged:`, and
//!      `NSTextInputClient` IME / dead-key / CJK / emoji-picker calls bypass `WKWebView` and
//!      arrive directly on `GpuSurfaceView` with zero WebKit round-trip.
//!    - `firstRectForCharacterRange:actualRange:` maps the active terminal cursor cell to macOS
//!      screen coordinates so IME candidate windows and press-and-hold accent menus appear
//!      directly at the terminal cursor.
//!    - Native menu shortcuts (`NSMenu`) still fire ahead of `keyDown:`; non-editing `Cmd` and
//!      registered app chords emit `SurfaceInputEvent::AppChord` and return `false` from
//!      `performKeyEquivalent:` so they reach `NSMenu` / `registerKeys` without leaking into the
//!      PTY. Hiding or detaching a focused surface automatically returns `firstResponder` to
//!      `WKWebView`.

#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod ime_view;
#[cfg(target_os = "macos")]
mod window_host;

/// CSS pixel rectangle relative to the invoking window's top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SurfaceRect {
    /// Convert top-left CSS coordinates into AppKit view coordinates inside a parent of
    /// `parent_height` points. Non-finite or negative sizes clamp to zero so CoreAnimation never
    /// receives NaN frames.
    pub fn to_appkit_rect(
        self,
        parent_height: f64,
        parent_is_flipped: bool,
    ) -> (f64, f64, f64, f64) {
        let x = sanitize_coord(self.x);
        let y = sanitize_coord(self.y);
        let width = sanitize_extent(self.width);
        let height = sanitize_extent(self.height);
        let parent_h = sanitize_extent(parent_height);
        let appkit_y = if parent_is_flipped {
            y
        } else {
            parent_h - (y + height)
        };
        (x, appkit_y, width, height)
    }

    /// Physical pixel dimensions for `CAMetalLayer.drawableSize` at device pixel ratio `dpr`.
    pub fn drawable_size(self, dpr: f64) -> (f64, f64) {
        let scale = sanitize_scale(dpr);
        let width = sanitize_extent(self.width);
        let height = sanitize_extent(self.height);
        if width <= 0.0 || height <= 0.0 {
            return (0.0, 0.0);
        }
        (
            (width * scale).round().max(1.0),
            (height * scale).round().max(1.0),
        )
    }
}

/// Active cursor cell geometry in surface-local top-left CSS points for IME candidate positioning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CursorRect {
    /// Convert a surface-local top-left CSS cursor rect to AppKit view-local coordinates.
    pub fn to_view_local(self, view_height: f64, view_is_flipped: bool) -> (f64, f64, f64, f64) {
        SurfaceRect {
            x: self.x,
            y: self.y,
            width: self.width.max(1.0),
            height: self.height.max(1.0),
        }
        .to_appkit_rect(view_height, view_is_flipped)
    }
}

/// Convert a view-local AppKit point into top-left CSS coordinates.
pub fn appkit_point_to_css(x: f64, y: f64, view_height: f64, view_is_flipped: bool) -> (f64, f64) {
    let px = sanitize_coord(x);
    let py = sanitize_coord(y);
    let css_y = if view_is_flipped {
        py
    } else {
        sanitize_extent(view_height) - py
    };
    (px, css_y)
}

/// Sanitize a display scale factor into a safe Retina range (`[1.0, 4.0]`).
pub fn sanitize_scale(dpr: f64) -> f64 {
    if dpr.is_finite() && dpr > 0.0 {
        dpr.clamp(1.0, 4.0)
    } else {
        1.0
    }
}

fn sanitize_coord(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn sanitize_extent(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// Unpremultiplied 8-bit sRGB color with alpha.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// Whether this color fills every pixel opaquely (`a == 255`).
    pub const fn is_opaque(self) -> bool {
        self.a == u8::MAX
    }

    /// Normalized `[0.0, 1.0]` sRGB channels `(r, g, b, a)`.
    pub fn to_srgb_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
            f64::from(self.a) / 255.0,
        )
    }
}

/// Terminal color palette synchronized from resolved CSS tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePalette {
    pub fg: Rgba,
    pub bg: Rgba,
    pub cursor: Rgba,
    #[serde(alias = "selection_bg")]
    pub selection_bg: Rgba,
    #[serde(alias = "selection_fg")]
    pub selection_fg: Option<Rgba>,
    pub ansi: [Rgba; 16],
}

/// Modifier flags carried by native keyboard, pointer, scroll, and pinch events.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
    pub caps_lock: bool,
}

/// Key combination reserved by the host webview (`registerKeys` / app chords).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReservedChord {
    pub key: String,
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
}

impl ReservedChord {
    /// Returns true when the chord matches a key string (ASCII case-insensitive) and modifiers.
    pub fn matches(&self, key: &str, modifiers: KeyModifiers) -> bool {
        self.key.eq_ignore_ascii_case(key)
            && self.shift == modifiers.shift
            && self.control == modifiers.control
            && self.option == modifiers.option
            && self.command == modifiers.command
    }
}

/// macOS virtual key codes for Mac terminal editing keys (`U2242`: `Cmd+Left`, `Cmd+Right`,
/// `Cmd+Backspace`, `Cmd+ForwardDelete`).
const MAC_KEYCODE_BACKSPACE: u16 = 51;
const MAC_KEYCODE_FORWARD_DELETE: u16 = 117;
const MAC_KEYCODE_LEFT_ARROW: u16 = 123;
const MAC_KEYCODE_RIGHT_ARROW: u16 = 124;

/// Decides whether a key equivalent belongs to app chrome (`NSMenu` / `registerKeys`) rather than
/// terminal input. Mac editing keys with `Command` stay in the terminal (`U2242`); all other
/// `Command` chords and explicit `reserved` chords route out to the host.
pub fn is_app_chord(
    key_code: u16,
    characters_ignoring_modifiers: Option<&str>,
    modifiers: KeyModifiers,
    reserved: &[ReservedChord],
) -> bool {
    if let Some(key) = characters_ignoring_modifiers
        && reserved.iter().any(|chord| chord.matches(key, modifiers))
    {
        return true;
    }
    if modifiers.command && !modifiers.control {
        let mac_terminal_editing = !modifiers.option
            && !modifiers.shift
            && matches!(
                key_code,
                MAC_KEYCODE_BACKSPACE
                    | MAC_KEYCODE_FORWARD_DELETE
                    | MAC_KEYCODE_LEFT_ARROW
                    | MAC_KEYCODE_RIGHT_ARROW
            );
        return !mac_terminal_editing;
    }
    false
}

/// Native key press or release payload bridged from AppKit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyEvent {
    pub key_code: u16,
    pub modifiers: KeyModifiers,
    pub characters: Option<String>,
    pub characters_ignoring_modifiers: Option<String>,
    pub is_repeat: bool,
    pub committed_text: Option<String>,
    pub command_selector: Option<String>,
}

/// Active IME preedit text and selection range (UTF-16 code-unit offsets as supplied by AppKit).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImePreedit {
    pub text: String,
    pub selected_start: usize,
    pub selected_length: usize,
}

/// Pointer interaction phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerKind {
    Down,
    Up,
    Dragged,
    Moved,
}

/// Mouse button identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerButton {
    Left,
    Right,
    Middle,
    Other(isize),
}

/// Pointer event in surface-local top-left CSS coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PointerEvent {
    pub kind: PointerKind,
    pub button: PointerButton,
    pub x: f64,
    pub y: f64,
    pub click_count: isize,
    pub modifiers: KeyModifiers,
}

/// Trackpad or mouse-wheel scroll delta in surface-local coordinates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrollEvent {
    pub delta_x: f64,
    pub delta_y: f64,
    pub has_precise_scrolling_deltas: bool,
    pub x: f64,
    pub y: f64,
    pub modifiers: KeyModifiers,
}

/// Trackpad pinch-to-zoom magnification delta.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinchEvent {
    pub magnification: f64,
    pub x: f64,
    pub y: f64,
    pub modifiers: KeyModifiers,
}

/// Unified input stream delivered from `GpuSurfaceHost` to the terminal host / webview bridge.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SurfaceInputEvent {
    KeyDown(KeyEvent),
    KeyUp(KeyEvent),
    ModifiersChanged(KeyModifiers),
    TextCommit { text: String },
    ImePreedit(ImePreedit),
    Pointer(PointerEvent),
    Scroll(ScrollEvent),
    Pinch(PinchEvent),
    AppChord(KeyEvent),
    FocusChanged { focused: bool },
    /// The native Copy action (`copy:`): the host writes the terminal's selection to the clipboard.
    Copy,
    /// The native Paste action (`paste:`), carrying the clipboard text.
    Paste { text: String },
}

/// Callback receiving native surface input events on the AppKit main thread.
pub type InputSink = Arc<dyn Fn(SurfaceInputEvent) + Send + Sync + 'static>;

/// Failure modes for native GPU surface attachment and updates.
#[derive(Debug, thiserror::Error)]
pub enum SurfaceError {
    #[error("native GPU surface operations require the main thread")]
    OffMainThread,
    #[error("native GPU surface host is only implemented on macOS")]
    UnsupportedPlatform,
    #[error("target window has no contentView")]
    MissingContentView,
    #[error("target surface is not attached to a live window")]
    MissingWindow,
    #[error("CAMetalLayer could not be created for GPU surface view")]
    LayerUnavailable,
    #[error("invalid native window or webview pointer")]
    InvalidHandle,
    #[error("GPU surface `{0}` is not attached")]
    NotFound(String),
    #[error("Tauri native handle failed: {0}")]
    Tauri(String),
}

/// Snapshot of a live surface's geometry and focus state for diagnostics and Wave 2 wiring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMetrics {
    pub frame: SurfaceRect,
    pub drawable_width: f64,
    pub drawable_height: f64,
    pub scale: f64,
    pub visible: bool,
    pub focused: bool,
}

#[cfg(not(target_os = "macos"))]
mod unsupported {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
    };

    use super::{
        CursorRect, InputSink, ReservedChord, Rgba, SurfaceError, SurfaceMetrics, SurfaceRect,
    };

    /// Cross-platform stub so non-macOS targets compile cleanly under `--features gpu-terminal`.
    pub struct GpuSurfaceHost;

    impl GpuSurfaceHost {
        pub fn set_rect(
            &self,
            _rect: SurfaceRect,
            _dpr: f64,
            _visible: bool,
        ) -> Result<(), SurfaceError> {
            Err(SurfaceError::UnsupportedPlatform)
        }

        pub fn set_background(&self, _bg: Rgba) {}

        pub fn set_cursor_rect(&self, _cursor: CursorRect) {}

        pub fn set_reserved_chords(&self, _chords: Vec<ReservedChord>) {}

        pub fn set_focused(&self, _focused: bool) -> Result<bool, SurfaceError> {
            Err(SurfaceError::UnsupportedPlatform)
        }

        pub fn is_focused(&self) -> bool {
            false
        }

        pub fn metal_layer_ptr(&self) -> Option<NonNull<c_void>> {
            None
        }

        pub fn create_wgpu_surface(
            &self,
        ) -> Result<(wgpu::Instance, wgpu::Surface<'static>), SurfaceError> {
            Err(SurfaceError::UnsupportedPlatform)
        }

        pub fn metrics(&self) -> SurfaceMetrics {
            SurfaceMetrics {
                frame: SurfaceRect::default(),
                drawable_width: 0.0,
                drawable_height: 0.0,
                scale: 1.0,
                visible: false,
                focused: false,
            }
        }

        pub fn detach(&self) {}
    }

    impl HasWindowHandle for GpuSurfaceHost {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            Err(HandleError::NotSupported)
        }
    }

    impl HasDisplayHandle for GpuSurfaceHost {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Err(HandleError::NotSupported)
        }
    }

    pub fn attach_webview_surface<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _rect: SurfaceRect,
        _dpr: f64,
        _on_input: Option<InputSink>,
    ) -> Result<SurfaceMetrics, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn attach_webview_surface_with_wgpu<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _rect: SurfaceRect,
        _dpr: f64,
        _on_input: Option<InputSink>,
    ) -> Result<(SurfaceMetrics, wgpu::Instance, wgpu::Surface<'static>), SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn set_webview_surface_rect<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _rect: SurfaceRect,
        _dpr: f64,
        _visible: bool,
    ) -> Result<SurfaceMetrics, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn set_webview_surface_background<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _bg: Rgba,
    ) -> Result<(), SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn set_webview_surface_cursor<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _cursor: CursorRect,
    ) -> Result<(), SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn set_webview_surface_focus<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _focused: bool,
    ) -> Result<bool, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn detach_webview_surface<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
    ) -> Result<bool, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn with_surface_host<T>(
        _terminal_id: &str,
        _f: impl FnOnce(&GpuSurfaceHost) -> T,
    ) -> Result<T, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "macos")]
pub use ime_view::copy_to_clipboard;

#[cfg(not(target_os = "macos"))]
/// Cross-platform stub so non-macOS targets compile cleanly under `--features gpu-terminal`.
pub fn copy_to_clipboard(_text: &str) {}

#[cfg(target_os = "macos")]
pub use window_host::{
    GpuSurfaceHost, attach_webview_surface, attach_webview_surface_with_wgpu,
    detach_webview_surface, set_webview_surface_background, set_webview_surface_cursor,
    set_webview_surface_focus, set_webview_surface_rect, with_surface_host,
};

#[cfg(not(target_os = "macos"))]
pub use unsupported::{
    GpuSurfaceHost, attach_webview_surface, attach_webview_surface_with_wgpu,
    detach_webview_surface, set_webview_surface_background, set_webview_surface_cursor,
    set_webview_surface_focus, set_webview_surface_rect, with_surface_host,
};

#[cfg(all(test, target_os = "macos"))]
pub(crate) use window_host::tests;
