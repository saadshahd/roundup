use gpu_terminal_host::contract::SurfaceRect as RoutingRect;
use gpu_terminal_host::mac_keys::{EditingKey, KeyEvent as MacKeyEvent, key_bytes};

mod host;
pub use host::{
    CursorRect, GpuSurfaceHost, InputSink, KeyEvent, KeyModifiers, PointerButton, PointerEvent,
    PointerKind, ReservedChord, Rgba, ScrollEvent, SurfaceError, SurfaceInputEvent, SurfaceMetrics,
    SurfaceRect, ThemePalette, attach_webview_surface_with_wgpu, copy_to_clipboard,
    detach_webview_surface, resync_webview_window_surfaces, set_webview_surface_background,
    set_webview_surface_cursor, set_webview_surface_focus, set_webview_surface_rect,
    set_webview_surface_reserved_chords,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: char,
    pub meta: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl Chord {
    pub const fn cmd(key: char) -> Self {
        Self {
            key,
            meta: true,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chords(Vec<Chord>);

impl Chords {
    pub fn new(chords: impl IntoIterator<Item = Chord>) -> Self {
        Self(chords.into_iter().collect())
    }

    pub fn contains(&self, press: Chord) -> bool {
        self.0.contains(&press)
    }
}

impl Default for Chords {
    fn default() -> Self {
        Self::new([Chord::cmd('f'), Chord::cmd('='), Chord::cmd('0')])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyRoute {
    App,
    Pty(&'static str),
    Text,
}

pub fn route_key(
    chords: &Chords,
    press: Chord,
    editing: Option<EditingKey>,
    composing: bool,
) -> KeyRoute {
    if composing {
        return KeyRoute::Text;
    }
    if chords.contains(press) {
        return KeyRoute::App;
    }
    let bytes = editing.and_then(|key| {
        key_bytes(MacKeyEvent {
            key,
            ctrl: press.ctrl,
            alt: press.alt,
            shift: press.shift,
            meta: press.meta,
            composing,
        })
    });
    bytes.map_or(KeyRoute::Text, KeyRoute::Pty)
}

pub fn command_bytes(selector: &str) -> Option<&'static str> {
    Some(match selector {
        "insertNewline:" => "\r",
        "insertTab:" => "\t",
        "insertBacktab:" => "\x1b[Z",
        "deleteBackward:" => "\x7f",
        "deleteForward:" => "\x1b[3~",
        "cancelOperation:" => "\x1b",
        "moveUp:" => "\x1b[A",
        "moveDown:" => "\x1b[B",
        "moveRight:" => "\x1b[C",
        "moveLeft:" => "\x1b[D",
        _ => return None,
    })
}

#[derive(Debug, Default)]
pub struct Composition {
    marked: Option<String>,
}

impl Composition {
    pub fn set_marked(&mut self, text: &str) {
        self.marked = (!text.is_empty()).then(|| text.to_owned());
    }

    pub fn is_marked(&self) -> bool {
        self.marked.is_some()
    }

    pub fn marked_len(&self) -> usize {
        self.marked
            .as_deref()
            .map_or(0, |text| text.encode_utf16().count())
    }

    pub fn commit(&mut self, text: &str) -> String {
        self.marked = None;
        text.to_owned()
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorCell {
    pub col: usize,
    pub row: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cell_width: f64,
    pub cell_height: f64,
}

pub fn cursor_rect(grid: Grid, cursor: CursorCell, view_height: f64) -> RoutingRect {
    RoutingRect {
        x: cursor.col as f64 * grid.cell_width,
        y: view_height - (cursor.row as f64 + 1.0) * grid.cell_height,
        width: grid.cell_width,
        height: grid.cell_height,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Responder {
    Surface,
    WebView,
}

#[derive(Clone, Debug)]
pub struct Layout {
    pub pane: RoutingRect,
    pub controls: Vec<RoutingRect>,
}

fn holds(rect: &RoutingRect, x: f64, y: f64) -> bool {
    x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height
}

impl Layout {
    pub fn responder_at(&self, x: f64, y: f64) -> Responder {
        let on_terminal = holds(&self.pane, x, y) && !self.controls.iter().any(|c| holds(c, x, y));
        if on_terminal {
            Responder::Surface
        } else {
            Responder::WebView
        }
    }
}

#[derive(Debug)]
pub struct Focus {
    current: Responder,
}

impl Default for Focus {
    fn default() -> Self {
        Self {
            current: Responder::WebView,
        }
    }
}

impl Focus {
    pub fn current(&self) -> Responder {
        self.current
    }

    pub fn pointer_down(&mut self, layout: &Layout, x: f64, y: f64) -> Responder {
        self.current = layout.responder_at(x, y);
        self.current
    }

    pub fn hide(&mut self) -> Responder {
        self.current = Responder::WebView;
        self.current
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceEvent {
    Text(String),
    Bytes(&'static str),
    Focus(bool),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const PANE: RoutingRect = RoutingRect {
        x: 240.0,
        y: 80.0,
        width: 960.0,
        height: 640.0,
    };
    const FIND: RoutingRect = RoutingRect {
        x: 500.0,
        y: 40.0,
        width: 320.0,
        height: 120.0,
    };

    pub fn gt3_a_click_on_the_terminal_region_focuses_the_surface_and_an_html_control_keeps_the_webview()
     {
        let layout = Layout {
            pane: PANE,
            controls: vec![FIND],
        };
        let mut focus = Focus::default();
        assert_eq!(
            focus.pointer_down(&layout, 300.0, 400.0),
            Responder::Surface
        );
        assert_eq!(focus.current(), Responder::Surface);
        assert_eq!(
            focus.pointer_down(&layout, 600.0, 100.0),
            Responder::WebView
        );
        assert_eq!(
            focus.pointer_down(&layout, 100.0, 400.0),
            Responder::WebView
        );
        assert_eq!(focus.current(), Responder::WebView);
    }

    pub fn gt3_b_hiding_or_detaching_a_focused_surface_returns_focus_to_the_webview() {
        let layout = Layout {
            pane: PANE,
            controls: vec![],
        };
        let mut focus = Focus::default();
        focus.pointer_down(&layout, 300.0, 400.0);
        assert_eq!(focus.current(), Responder::Surface);
        assert_eq!(focus.hide(), Responder::WebView);
        assert_eq!(focus.current(), Responder::WebView);
    }

    pub fn gt4_a_marked_text_commits_to_the_pty_and_the_candidate_rect_follows_the_cursor_cell() {
        let mut composition = Composition::default();
        composition.set_marked("にほ");
        assert!(composition.is_marked());
        assert_eq!(composition.marked_len(), 2);
        assert_eq!(composition.commit("日本"), "日本");
        assert!(!composition.is_marked());
        composition.set_marked("é");
        composition.unmark();
        assert!(!composition.is_marked());

        let grid = Grid {
            cell_width: 8.0,
            cell_height: 16.0,
        };
        let rect = cursor_rect(grid, CursorCell { col: 3, row: 1 }, 640.0);
        assert_eq!(
            rect,
            RoutingRect {
                x: 24.0,
                y: 608.0,
                width: 8.0,
                height: 16.0
            }
        );
    }

    pub fn gt4_b_app_chords_reach_the_webview_and_typed_and_editing_keys_reach_the_pty() {
        let chords = Chords::default();
        for key in ['f', '=', '0'] {
            assert_eq!(
                route_key(&chords, Chord::cmd(key), None, false),
                KeyRoute::App,
                "Cmd+{key}"
            );
        }
        assert_eq!(
            route_key(&chords, Chord::cmd('k'), None, false),
            KeyRoute::Text
        );
        let plain = Chord {
            meta: false,
            ..Chord::cmd('f')
        };
        assert_eq!(route_key(&chords, plain, None, false), KeyRoute::Text);

        let alt = Chord {
            key: '\u{7f}',
            meta: false,
            ctrl: false,
            alt: true,
            shift: false,
        };
        assert_eq!(
            route_key(&chords, alt, Some(EditingKey::Backspace), false),
            KeyRoute::Pty("\x1b\x7f")
        );
        let cmd = Chord::cmd('\u{7f}');
        assert_eq!(
            route_key(&chords, cmd, Some(EditingKey::Backspace), false),
            KeyRoute::Pty("\x15")
        );
        assert_eq!(
            route_key(&chords, Chord::cmd('f'), None, true),
            KeyRoute::Text,
            "a composing key never leaves the input context"
        );
        assert_eq!(command_bytes("insertNewline:"), Some("\r"));
        assert_eq!(command_bytes("noteNumberOfItemsChanged:"), None);
    }

    pub(crate) fn run() {
        let mut tests: Vec<(&str, fn())> = vec![
            (
                "gt3_a_click_on_the_terminal_region_focuses_the_surface_and_an_html_control_keeps_the_webview",
                gt3_a_click_on_the_terminal_region_focuses_the_surface_and_an_html_control_keeps_the_webview,
            ),
            (
                "gt3_b_hiding_or_detaching_a_focused_surface_returns_focus_to_the_webview",
                gt3_b_hiding_or_detaching_a_focused_surface_returns_focus_to_the_webview,
            ),
            (
                "gt4_a_marked_text_commits_to_the_pty_and_the_candidate_rect_follows_the_cursor_cell",
                gt4_a_marked_text_commits_to_the_pty_and_the_candidate_rect_follows_the_cursor_cell,
            ),
            (
                "gt4_b_app_chords_reach_the_webview_and_typed_and_editing_keys_reach_the_pty",
                gt4_b_app_chords_reach_the_webview_and_typed_and_editing_keys_reach_the_pty,
            ),
            (
                "gt3_gt4_host_geometry_chords_and_entrypoints",
                super::host::gt3_gt4_host_geometry_chords_and_entrypoints,
            ),
        ];
        #[cfg(target_os = "macos")]
        tests.extend([
            (
                "gt3_coordinate_flip_and_drawable_size_are_exact",
                super::host::tests::p2_coordinate_flip_and_drawable_size_are_exact as fn(),
            ),
            (
                "gt3_surface_composites_below_webview_and_above_vibrancy",
                super::host::tests::p2_surface_composites_below_webview_and_above_vibrancy,
            ),
            (
                "gt3_zero_rect_opaque_and_zorder_recovery",
                super::host::tests::gt3_zero_rect_opaque_and_zorder_recovery,
            ),
            (
                "gt3_webview_origin_window_resize_and_backing_scale_resync",
                super::host::tests::gt3_webview_origin_window_resize_and_backing_scale_resync,
            ),
            (
                "gt3_window_focus_resync_keeps_an_opaque_terminal_layer_opaque",
                super::host::opacity_tests::gt3_window_focus_resync_keeps_an_opaque_terminal_layer_opaque,
            ),
            (
                "gt3a_window_resync_scopes_to_target_window_and_preserves_hidden_surfaces",
                super::host::tests::gt3a_window_resync_scopes_to_target_window_and_preserves_hidden_surfaces,
            ),
            (
                "gt4_keys_reach_the_sink_and_app_chords_yield_to_the_webview",
                super::host::tests::gt4_keys_reach_the_sink_and_app_chords_yield_to_the_webview,
            ),
            (
                "gt4a_dead_key_marks_then_commits_the_accented_character_once",
                super::host::tests::gt4a_dead_key_marks_then_commits_the_accented_character_once,
            ),
            (
                "gt4d_pinyin_marked_text_streams_as_preedit_and_commit_clears_it",
                super::host::tests::ime::gt4d_pinyin_marked_text_streams_as_preedit_and_commit_clears_it,
            ),
            (
                "gt4b_cmd_f_equals_and_zero_reach_the_webview_as_one_app_chord_each",
                super::host::tests::gt4b_cmd_f_equals_and_zero_reach_the_webview_as_one_app_chord_each,
            ),
            (
                "gt4_ime_marked_text_cursor_rect_and_focus_handoff",
                super::host::tests::p2_ime_marked_text_cursor_rect_and_focus_handoff,
            ),
            (
                "gt4_set_focused_false_restores_webview_first_responder_and_stops_key_capture",
                super::host::focus_tests::gt4_set_focused_false_restores_webview_first_responder_and_stops_key_capture,
            ),
            (
                "gt4_restore_webview_focus_preserves_sibling_surface_and_native_editor",
                super::host::focus_tests::gt4_restore_webview_focus_preserves_sibling_surface_and_native_editor,
            ),
            (
                "gt4_restore_webview_focus_recovers_orphaned_window_first_responder",
                super::host::focus_tests::gt4_restore_webview_focus_recovers_orphaned_window_first_responder,
            ),
            (
                "gt4_restore_webview_focus_falls_back_to_wkwebview_in_content_view",
                super::host::focus_tests::gt4_restore_webview_focus_falls_back_to_wkwebview_in_content_view,
            ),
            (
                "gt11_gt19_cursor_rect_updates_off_main_thread_without_blocking",
                super::host::tests::ime::gt11_gt19_cursor_rect_updates_off_main_thread_without_blocking,
            ),
            (
                "u418_a_pasteboard_png_is_kept_and_a_tiff_becomes_png",
                super::host::paste_tests::u418_a_pasteboard_png_is_kept_and_a_tiff_becomes_png,
            ),
            (
                "u7659a_a_pasteboard_file_url_yields_its_path",
                super::host::paste_tests::u7659a_a_pasteboard_file_url_yields_its_path,
            ),
        ]);
        let args: Vec<_> = std::env::args().collect();
        if args.iter().any(|arg| arg == "--list") {
            if !args.iter().any(|arg| arg == "--ignored") {
                for (name, _) in &tests {
                    println!("{name}: test");
                }
            }
            return;
        }
        let named = args
            .iter()
            .any(|arg| tests.iter().any(|(name, _)| arg == name));
        for (name, test) in &tests {
            if !named || args.iter().any(|arg| arg == name) {
                test();
                println!("test {name} ... ok");
            }
        }
    }
}
