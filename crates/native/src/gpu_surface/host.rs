#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::Arc;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
mod ime_view;
#[cfg(target_os = "macos")]
mod window_host;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl SurfaceRect {
    pub(crate) fn to_appkit_rect(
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

    pub(crate) fn drawable_size(self, dpr: f64) -> (f64, f64) {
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CursorRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl CursorRect {
    pub(crate) fn to_view_local(
        self,
        view_height: f64,
        view_is_flipped: bool,
    ) -> (f64, f64, f64, f64) {
        SurfaceRect {
            x: self.x,
            y: self.y,
            width: self.width.max(1.0),
            height: self.height.max(1.0),
        }
        .to_appkit_rect(view_height, view_is_flipped)
    }
}

pub(crate) fn appkit_point_to_css(
    x: f64,
    y: f64,
    view_height: f64,
    view_is_flipped: bool,
) -> (f64, f64) {
    let px = sanitize_coord(x);
    let py = sanitize_coord(y);
    let css_y = if view_is_flipped {
        py
    } else {
        sanitize_extent(view_height) - py
    };
    (px, css_y)
}

pub(crate) fn sanitize_scale(dpr: f64) -> f64 {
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub(crate) const fn is_opaque(self) -> bool {
        self.a == u8::MAX
    }

    pub(crate) fn to_srgb_f64(self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.r) / 255.0,
            f64::from(self.g) / 255.0,
            f64::from(self.b) / 255.0,
            f64::from(self.a) / 255.0,
        )
    }
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub option: bool,
    pub command: bool,
    pub caps_lock: bool,
}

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
    pub(crate) fn matches(&self, key: &str, modifiers: KeyModifiers) -> bool {
        self.key.eq_ignore_ascii_case(key)
            && self.shift == modifiers.shift
            && self.control == modifiers.control
            && self.option == modifiers.option
            && self.command == modifiers.command
    }
}

const MAC_KEYCODE_BACKSPACE: u16 = 51;
const MAC_KEYCODE_FORWARD_DELETE: u16 = 117;
const MAC_KEYCODE_LEFT_ARROW: u16 = 123;
const MAC_KEYCODE_RIGHT_ARROW: u16 = 124;

pub(crate) fn is_app_chord(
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

pub(crate) fn is_webview_first_chord(
    characters_ignoring_modifiers: Option<&str>,
    modifiers: KeyModifiers,
    reserved: &[ReservedChord],
) -> bool {
    let Some(key) = characters_ignoring_modifiers else {
        return false;
    };
    reserved.iter().any(|chord| chord.matches(key, modifiers))
        || (modifiers.command
            && !modifiers.control
            && !modifiers.option
            && matches!(key, "f" | "=" | "+" | "-" | "0"))
}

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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImePreedit {
    pub text: String,
    pub selected_start: usize,
    pub selected_length: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerKind {
    Down,
    Up,
    Dragged,
    Moved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerButton {
    Left,
    Right,
    Middle,
    Other(isize),
}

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinchEvent {
    pub magnification: f64,
    pub x: f64,
    pub y: f64,
    pub modifiers: KeyModifiers,
}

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
    Copy,
    Paste { text: String },
    PasteImage { png: Vec<u8> },
    PasteFiles { paths: Vec<String> },
}

pub type InputSink = Arc<dyn Fn(SurfaceInputEvent) + Send + Sync + 'static>;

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
    use super::{
        CursorRect, InputSink, ReservedChord, Rgba, SurfaceError, SurfaceMetrics, SurfaceRect,
    };

    pub struct GpuSurfaceHost;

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

    pub fn set_webview_surface_reserved_chords<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
        _chords: Vec<ReservedChord>,
    ) -> Result<(), SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn detach_webview_surface<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _terminal_id: String,
    ) -> Result<bool, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }

    pub fn resync_webview_window_surfaces<R: tauri::Runtime>(
        _webview: &tauri::WebviewWindow<R>,
        _scale_override: Option<f64>,
    ) -> Result<Vec<(String, SurfaceMetrics)>, SurfaceError> {
        Err(SurfaceError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "macos")]
pub use ime_view::copy_to_clipboard;

#[cfg(not(target_os = "macos"))]
pub fn copy_to_clipboard(_text: &str) {}

#[cfg(target_os = "macos")]
pub use window_host::{
    GpuSurfaceHost, attach_webview_surface_with_wgpu, detach_webview_surface,
    resync_webview_window_surfaces, set_webview_surface_background, set_webview_surface_cursor,
    set_webview_surface_focus, set_webview_surface_rect, set_webview_surface_reserved_chords,
};

#[cfg(not(target_os = "macos"))]
pub use unsupported::{
    GpuSurfaceHost, attach_webview_surface_with_wgpu, detach_webview_surface,
    resync_webview_window_surfaces, set_webview_surface_background, set_webview_surface_cursor,
    set_webview_surface_focus, set_webview_surface_rect, set_webview_surface_reserved_chords,
};

#[cfg(all(test, target_os = "macos"))]
pub(crate) use ime_view::paste_tests;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use window_host::focus_tests;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use window_host::opacity_tests;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use window_host::tests;

#[cfg(test)]
pub(crate) fn gt3_gt4_host_geometry_chords_and_entrypoints() {
    let rect = SurfaceRect {
        x: 10.0,
        y: 20.0,
        width: 400.0,
        height: 200.0,
    };
    assert_eq!(
        rect.to_appkit_rect(600.0, false),
        (10.0, 380.0, 400.0, 200.0)
    );
    assert_eq!(rect.drawable_size(2.0), (800.0, 400.0));
    assert_eq!(
        CursorRect {
            x: 8.0,
            y: 16.0,
            width: 8.0,
            height: 16.0,
        }
        .to_view_local(200.0, false),
        (8.0, 168.0, 8.0, 16.0)
    );
    assert_eq!(appkit_point_to_css(12.0, 40.0, 200.0, false), (12.0, 160.0));
    assert_eq!(sanitize_scale(f64::NAN), 1.0);
    assert!(is_app_chord(
        3,
        Some("f"),
        KeyModifiers {
            command: true,
            ..KeyModifiers::default()
        },
        &[],
    ));
    for key in ["f", "=", "0"] {
        assert!(is_webview_first_chord(
            Some(key),
            KeyModifiers {
                command: true,
                ..KeyModifiers::default()
            },
            &[],
        ));
    }
    assert!(!is_webview_first_chord(
        Some("c"),
        KeyModifiers {
            command: true,
            ..KeyModifiers::default()
        },
        &[],
    ));
    let _ = attach_webview_surface_with_wgpu::<tauri::Wry>;
    let _ = set_webview_surface_rect::<tauri::Wry>;
    let _ = set_webview_surface_background::<tauri::Wry>;
    let _ = set_webview_surface_cursor::<tauri::Wry>;
    let _ = set_webview_surface_focus::<tauri::Wry>;
    let _ = set_webview_surface_reserved_chords::<tauri::Wry>;
    let _ = detach_webview_surface::<tauri::Wry>;
    #[cfg(target_os = "macos")]
    {
        assert_eq!(GpuSurfaceHost::with_layer_transaction(|| 42), 42);
        let _ = GpuSurfaceHost::sync_webview_rect_with_transaction::<tauri::Wry, fn(), ()>;
    }
    #[cfg(not(target_os = "macos"))]
    copy_to_clipboard("smoke");
}

#[cfg(test)]
#[test]
fn gt27_option_digit_is_an_app_chord_only_when_reserved() {
    let option = KeyModifiers {
        option: true,
        ..KeyModifiers::default()
    };
    let reserved = [ReservedChord {
        key: "1".to_owned(),
        shift: false,
        control: false,
        option: true,
        command: false,
    }];
    assert!(!is_app_chord(18, Some("1"), option, &[]));
    assert!(is_app_chord(18, Some("1"), option, &reserved));
    assert!(!is_app_chord(19, Some("2"), option, &reserved));
    assert!(!is_app_chord(
        18,
        Some("1"),
        KeyModifiers {
            option: true,
            shift: true,
            ..KeyModifiers::default()
        },
        &reserved
    ));
}
