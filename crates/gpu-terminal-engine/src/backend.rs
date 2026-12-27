use std::collections::BTreeMap;
use std::time::Instant;

use ghostty_vt::{
    EXTRAS_ALL, Formatter, Key, KeyAction, KeyEncoder, KeyEvent, Mods, MouseAction, MouseButton,
    MouseEncoder, MouseEvent, OptionAsAlt, Paste, PointCoord, PointTag, ScrollViewport, Terminal,
};
use gpu_terminal_host::contract::{
    Screen, ScrollPlace, ScrollRange, SerializedScreen, Size, TerminalBackend, TerminalEvent,
    ThemePalette, TurnRow,
};
use gpu_terminal_host::links::{BundledSuffixes, SuffixSource};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::scroll_anchor;
use gpu_terminal_host::turns::SelectRange;

use crate::cursor_blink::{CursorBlink, Surroundings};
use crate::effects::{self, ClipboardWriter, ProgramCopies, SchemeFlag, Signal, SignalQueue};
use crate::events::{LinkHover, TerminalEngineEvent};
use crate::frame_bridge::FrameBridge;
use crate::link_hit::RowCache;
use crate::screen_view::ScreenView;
use crate::shift;
use crate::turns_ux::SemanticTurnTracker;
use crate::{EngineError, osc, theme};

mod frame;
mod select;

use select::Selecting;

const UNKNOWN_MAX_BYTES: usize = 4096;
const CELL_WIDTH_PX: u32 = 8;
const CELL_HEIGHT_PX: u32 = 16;
const SCROLLBACK_LINES: usize = 10_000;
const SCROLLBACK_MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseGeometry {
    pub screen_width: u32,
    pub screen_height: u32,
    pub cell_width: u32,
    pub cell_height: u32,
}

pub struct GhosttyBackend {
    view: ScreenView,
    bridge: FrameBridge,
    tracker: SemanticTurnTracker,
    pictures: Pictures,
    queue: SignalQueue,
    copies: ProgramCopies,
    scheme: SchemeFlag,
    encoder: KeyEncoder,
    mouse: MouseEncoder,
    theme: ThemePalette,
    focused: bool,
    surroundings: Surroundings,
    blink: CursorBlink,
    geometry: MouseGeometry,
    dpr: f32,
    padding_px: [u32; 4],
    selecting: Selecting,
    hover_px: Option<(f32, f32)>,
    hover_stale: bool,
    hovered_link: Option<LinkHover>,
    link_rows: RowCache,
    suffixes: Box<dyn SuffixSource>,
    events: Vec<TerminalEngineEvent>,
    sink: Option<Box<dyn FnMut(TerminalEvent) + Send>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WheelTarget {
    #[default]
    Viewport,
    Mouse,
    Arrows,
}

impl GhosttyBackend {
    pub fn new(size: Size, theme: ThemePalette) -> Result<Self, EngineError> {
        let mut terminal = Terminal::new(size.cols, size.rows, Some(SCROLLBACK_LINES))?;
        terminal.set_scrollback_bytes(SCROLLBACK_MAX_BYTES)?;
        terminal.resize(size.cols, size.rows, CELL_WIDTH_PX, CELL_HEIGHT_PX)?;
        let queue = SignalQueue::default();
        let copies = ProgramCopies::default();
        let scheme = SchemeFlag::new(theme::color_scheme(&theme));
        let bridge = FrameBridge::new()?;
        terminal.set_effects(
            effects::build(&queue, &copies, &scheme, bridge.capture().clone()),
            UNKNOWN_MAX_BYTES,
        )?;
        theme::apply(&mut terminal, &theme)?;
        terminal.set_default_cursor_blink(true)?;
        Ok(Self {
            view: ScreenView::new(terminal),
            bridge,
            tracker: SemanticTurnTracker::new(),
            pictures: Pictures::new(),
            queue,
            copies,
            scheme,
            encoder: KeyEncoder::new()?,
            mouse: MouseEncoder::new()?,
            theme,
            focused: false,
            surroundings: Surroundings {
                window_active: true,
                reduce_motion: false,
            },
            blink: CursorBlink::new(Instant::now()),
            geometry: MouseGeometry {
                screen_width: u32::from(size.cols.max(1)) * CELL_WIDTH_PX,
                screen_height: u32::from(size.rows.max(1)) * CELL_HEIGHT_PX,
                cell_width: CELL_WIDTH_PX,
                cell_height: CELL_HEIGHT_PX,
            },
            dpr: 1.0,
            padding_px: [0; 4],
            selecting: Selecting::default(),
            hover_px: None,
            hover_stale: false,
            hovered_link: None,
            link_rows: RowCache::default(),
            suffixes: Box::new(BundledSuffixes),
            events: Vec::new(),
            sink: None,
        })
    }

    pub fn set_clipboard_writer(&mut self, writer: ClipboardWriter) {
        self.copies.set_writer(writer);
    }

    fn emit(&mut self, event: TerminalEngineEvent) {
        if let (Some(sink), Some(host)) = (self.sink.as_mut(), event.to_host_event()) {
            sink(host);
        }
        self.events.push(event);
    }

    fn emit_input(&mut self, bytes: Vec<u8>, user_input: bool) {
        if !bytes.is_empty() {
            self.emit(TerminalEngineEvent::Input { bytes, user_input });
        }
    }

    fn emit_typed(&mut self, bytes: Vec<u8>, action: KeyAction) {
        if !bytes.is_empty() && action != KeyAction::Release {
            self.end_highlight();
        }
        self.emit_input(bytes, true);
    }

    fn settle(&mut self) {
        self.settle_replies(false);
    }

    fn settle_replies(&mut self, reply_is_user_input: bool) {
        for signal in self.queue.drain() {
            match signal {
                Signal::Reply(bytes) => {
                    if reply_is_user_input || osc::forwards_reply(&bytes) {
                        self.emit_input(bytes, reply_is_user_input);
                    }
                }
                Signal::Title(title) => self.emit(TerminalEngineEvent::Title(title)),
                Signal::Pwd(pwd) => {
                    self.tracker.record_osc7(&pwd);
                    self.emit(TerminalEngineEvent::Pwd(pwd));
                }
                Signal::Prompt(event) => {
                    self.tracker
                        .apply_semantic_prompt(self.view.terminal(), &event);
                }
                Signal::Status(status) => {
                    self.tracker.record_program_status(&status);
                    self.emit(TerminalEngineEvent::ProgramStatus(status));
                }
            }
        }
    }

    fn scroll_range(&self) -> Option<ScrollRange> {
        let bar = self.view.terminal().scrollbar().ok()?;
        Some(ScrollRange {
            visible_rows: usize::try_from(bar.len).ok()?,
            total_rows: usize::try_from(bar.total).ok()?,
        })
    }

    fn emit_scroll(&mut self) {
        if let Some(range) = self.scroll_range() {
            self.emit(TerminalEngineEvent::Scroll(range));
        }
    }

    pub fn key_input(
        &mut self,
        key: Key,
        mods: Mods,
        action: KeyAction,
        text: Option<&str>,
    ) -> Result<bool, EngineError> {
        if mods & ghostty_vt::GHOSTTY_MODS_SUPER != 0 {
            return Ok(false);
        }
        self.encoder.set_from_terminal(self.view.terminal())?;
        let mut event = KeyEvent::new()?;
        event.action(action).key(key).mods(mods);
        if let Some(text) = text {
            event.text(text);
        }
        let bytes = self.encoder.encode(&event)?;
        let sent = !bytes.is_empty();
        self.emit_typed(bytes, action);
        Ok(sent)
    }

    pub fn mouse_input(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        position: (f32, f32),
        geometry: MouseGeometry,
    ) -> Result<bool, EngineError> {
        self.mouse.set_from_terminal(self.view.terminal())?;
        self.mouse.size(
            geometry.screen_width,
            geometry.screen_height,
            geometry.cell_width,
            geometry.cell_height,
        )?;
        let mut event = MouseEvent::new()?;
        event
            .action(action)
            .mods(mods)
            .position(position.0, position.1);
        match button {
            Some(button) => event.button(button),
            None => event.no_button(),
        };
        let bytes = self.mouse.encode(&event)?;
        let sent = !bytes.is_empty();
        self.emit_input(bytes, true);
        Ok(sent)
    }

    pub fn editing_key(&mut self, event: MacKeyEvent) -> bool {
        match mac_keys::key_bytes(event) {
            Some(bytes) => {
                self.emit_typed(bytes.as_bytes().to_vec(), KeyAction::Press);
                true
            }
            None => false,
        }
    }

    pub fn commit_text(&mut self, text: &str) {
        self.emit_typed(text.as_bytes().to_vec(), KeyAction::Press);
    }

    fn content_changed(&mut self) {
        self.link_rows.get_mut().clear();
        self.bridge.mark_content_dirty();
    }

    fn mutate_terminal(&mut self) -> &mut Terminal {
        self.content_changed();
        self.view.terminal_mut()
    }

    pub fn paste(&mut self, text: &str) -> Result<bool, EngineError> {
        if text.is_empty() {
            return Ok(true);
        }
        self.end_highlight();
        let accepted = self.mutate_terminal().paste(&Paste::text(text))?;
        self.settle_replies(true);
        Ok(accepted)
    }

    pub(crate) fn theme(&self) -> &ThemePalette {
        &self.theme
    }

    pub(crate) fn set_pixel_geometry(&mut self, geometry: MouseGeometry) {
        self.geometry = geometry;
        if let (Ok(cols), Ok(rows)) = (self.view.terminal().cols(), self.view.terminal().rows()) {
            let _ = self.mutate_terminal().resize(
                cols,
                rows,
                geometry.cell_width.max(1),
                geometry.cell_height.max(1),
            );
        }
    }

    pub(crate) fn set_padding_px(&mut self, left: u32, top: u32, right: u32, bottom: u32) {
        self.padding_px = [left, top, right, bottom];
    }

    pub(crate) fn set_dpr(&mut self, dpr: f32) {
        self.dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            1.0
        };
    }

    pub(crate) fn reset(&mut self) {
        self.end_highlight();
        self.selecting = Selecting::default();
        self.mutate_terminal().vt_write(b"\x1bc");
        let _ = self
            .mutate_terminal()
            .scroll_viewport(ScrollViewport::Bottom);
        self.tracker = SemanticTurnTracker::new();
        self.pictures = Pictures::new();
        self.settle();
        self.hover_stale = true;
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    pub(crate) fn is_at_bottom(&self) -> bool {
        self.view.viewport_y() >= self.view.base_y()
    }

    pub(crate) fn is_mouse_tracking(&self) -> bool {
        self.view.terminal().mouse_tracking().unwrap_or(false)
    }

    fn mode(&self, mode: ghostty_vt::Mode) -> bool {
        self.view.terminal().mode(mode).unwrap_or(false)
    }

    pub(crate) fn cursor_keys(&self) -> bool {
        self.mode(ghostty_vt::Mode::CursorKeys)
    }

    pub(crate) fn wheel_target(&self) -> WheelTarget {
        if self.is_mouse_tracking() {
            WheelTarget::Mouse
        } else if self.view.terminal().active_screen() == Ok(ghostty_vt::Screen::Alternate)
            && self.mode(ghostty_vt::Mode::MouseAlternateScroll)
        {
            WheelTarget::Arrows
        } else {
            WheelTarget::Viewport
        }
    }

    pub(crate) fn wheel_arrows(&mut self, up: bool, count: usize) -> Vec<TerminalEngineEvent> {
        let arrow: &[u8] = match (self.cursor_keys(), up) {
            (false, true) => b"\x1b[A",
            (false, false) => b"\x1b[B",
            (true, true) => b"\x1bOA",
            (true, false) => b"\x1bOB",
        };
        self.emit_input(arrow.repeat(count), false);
        self.drain_events()
    }

    pub(crate) fn scroll_place(&self) -> Option<ScrollPlace> {
        scroll_anchor::read_scroll_place(self.view.base_y(), self.view.viewport_y(), |row| {
            self.view.line_trimmed(row)
        })
    }

    pub(crate) fn restore_scroll(&mut self, place: &ScrollPlace) {
        let target = scroll_anchor::resolve_scroll_line(self.view.base_y(), place, |row| {
            self.view.line_trimmed(row)
        });
        self.restore_scroll_and_refresh(target);
    }

    fn restore_scroll_and_refresh(&mut self, target: usize) {
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Row(target));
        self.refresh_hover();
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    pub(crate) fn set_pictures(&mut self, pictures: Option<&BTreeMap<String, String>>) {
        self.pictures.set_pictures(pictures);
    }

    pub(crate) fn resolve_picture_path(&self, id: &str) -> Option<&str> {
        self.pictures.resolve_picture_path(id)
    }

    pub(crate) fn handle_key_event(
        &mut self,
        action: KeyAction,
        key: Key,
        mods: Mods,
        text: Option<&str>,
        unshifted_codepoint: Option<u32>,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.encoder.set_from_terminal(self.view.terminal())?;
        self.encoder.macos_option_as_alt(OptionAsAlt::True)?;
        let event = shift::key_event(action, key, mods, text, unshifted_codepoint)?;
        let bytes = self.encoder.encode(&event)?;
        self.emit_typed(bytes, action);
        Ok(self.drain_events())
    }

    fn cell_at_px(&self, x_px: f32, y_px: f32) -> Option<(usize, usize)> {
        let term_x = x_px - (self.padding_px[0] as f32);
        let term_y = y_px - (self.padding_px[1] as f32);
        if term_x < 0.0 || term_y < 0.0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let col = (term_x / (self.geometry.cell_width.max(1) as f32)).floor() as usize;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let row = (term_y / (self.geometry.cell_height.max(1) as f32)).floor() as usize;
        Some((col, row))
    }

    fn set_hovered_link(&mut self, next: Option<LinkHover>) {
        if self.hovered_link != next {
            self.hovered_link = next.clone();
            self.emit(TerminalEngineEvent::HoverLink(next));
        }
    }

    pub(crate) fn refresh_stale_hover(&mut self) {
        if self.hover_stale {
            self.refresh_hover();
        }
    }

    fn refresh_hover(&mut self) {
        self.hover_stale = false;
        let next = self
            .hover_px
            .and_then(|(x, y)| self.cell_at_px(x, y))
            .and_then(|(col, row)| self.link_hit_at(col, row))
            .filter(|hover| !hover.segments.is_empty());
        self.set_hovered_link(next);
    }

    pub(crate) fn memory_bytes(&self) -> Result<u64, EngineError> {
        Ok(self.view.terminal().memory_bytes()?)
    }

    pub(crate) fn compress_step(&mut self) -> Result<bool, EngineError> {
        Ok(self.view.terminal_mut().compress_step()?)
    }

    pub(crate) fn clear_hover(&mut self) -> Vec<TerminalEngineEvent> {
        self.hover_px = None;
        self.set_hovered_link(None);
        self.drain_events()
    }

    pub(crate) fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
        click_count: isize,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        if action == MouseAction::Motion {
            self.hover_px = Some((x_px, y_px));
            if button.is_none() {
                self.refresh_hover();
            }
        }
        if self.select_with_pointer(action, button, mods, (x_px, y_px), click_count) {
            return Ok(self.drain_events());
        }

        if self.is_mouse_tracking() {
            self.mouse.set_from_terminal(self.view.terminal())?;
            let [left, top, right, bottom] = self.padding_px;
            self.mouse.size_with_padding(
                self.geometry.screen_width,
                self.geometry.screen_height,
                self.geometry.cell_width.max(1),
                self.geometry.cell_height.max(1),
                top,
                bottom,
                right,
                left,
            )?;
            let wheel = matches!(button, Some(MouseButton::Four | MouseButton::Five));
            let any_pressed = match action {
                MouseAction::Press => button.is_some() && !wheel,
                MouseAction::Motion => button.is_some(),
                MouseAction::Release => false,
            };
            self.mouse.any_button_pressed(any_pressed)?;
            let mut event = MouseEvent::new()?;
            event.action(action).mods(mods).position(x_px, y_px);
            match button {
                Some(btn) => event.button(btn),
                None => event.no_button(),
            };
            let bytes = self.mouse.encode(&event)?;
            self.emit_input(bytes, !wheel);
            return Ok(self.drain_events());
        }

        Ok(self.drain_events())
    }

    fn link_hit_at(&self, col: usize, row: usize) -> Option<LinkHover> {
        crate::link_hit::link_hit_at(
            &self.view,
            col,
            row,
            self.suffixes.as_ref(),
            &self.link_rows,
        )
    }

    pub fn set_preedit(&mut self, text: &str) {
        if !text.is_empty() {
            self.end_highlight();
        }
        self.bridge.set_preedit(text);
    }

    pub(crate) fn invalidate_bridge(&mut self) {
        self.bridge.invalidate();
    }

    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
        self.content_changed();
        self.tracker.toggle_turn_fold(turn_index)
    }

    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        let range = self
            .tracker
            .select_turn(index, extend, self.view.terminal())?;
        let cols = self.view.terminal().cols().unwrap_or(80);
        let end_x = cols.saturating_sub(1);
        if let (Ok(start_y), Ok(end_y)) = (
            u32::try_from(range.first_row),
            u32::try_from(range.last_row),
        ) && let Ok(sel) = self.view.terminal().select_range(
            PointTag::Screen,
            PointCoord { x: 0, y: start_y },
            PointTag::Screen,
            PointCoord { x: end_x, y: end_y },
            false,
        ) {
            self.highlight(Some(&sel));
        }
        Some(range)
    }

    pub fn tracker(&self) -> &SemanticTurnTracker {
        &self.tracker
    }

    #[must_use]
    pub fn turns(&self) -> Vec<TurnRow> {
        self.tracker.rows(self.view.terminal())
    }

    pub(crate) fn terminal(&self) -> &Terminal {
        self.view.terminal()
    }

    pub(crate) fn terminal_mut(&mut self) -> &mut Terminal {
        self.mutate_terminal()
    }

    pub fn drain_events(&mut self) -> Vec<TerminalEngineEvent> {
        std::mem::take(&mut self.events)
    }
}

impl TerminalBackend for GhosttyBackend {
    fn write(&mut self, bytes: &[u8]) {
        self.content_changed();
        self.selecting.recheck();
        self.copies.expect_from(bytes);
        let mut rest = bytes;
        while !rest.is_empty() {
            let (consumed, ended) = self
                .view
                .terminal_mut()
                .vt_write_until_osc_end(rest)
                .unwrap_or((rest.len(), false));
            let consumed = consumed.min(rest.len());
            if ended {
                self.settle();
            }
            if consumed == 0 {
                self.view.terminal_mut().vt_write(rest);
                break;
            }
            rest = rest.get(consumed..).unwrap_or_default();
        }
        self.settle();
        self.tracker.prune_evicted();
        self.hover_stale = true;
        self.emit(TerminalEngineEvent::Frame);
    }

    fn resize(&mut self, size: Size) {
        let _ = self
            .mutate_terminal()
            .resize(size.cols, size.rows, CELL_WIDTH_PX, CELL_HEIGHT_PX);
        self.selecting.recheck();
        self.settle();
        self.hover_stale = true;
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_theme(&mut self, theme: ThemePalette) {
        self.scheme.set(theme::color_scheme(&theme));
        let _ = theme::apply(self.mutate_terminal(), &theme);
        self.theme = theme;
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_font(&mut self, _family: String, _size: f32, _line_height: f32) {
        self.content_changed();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.blink.restart(Instant::now());
        if self.mode(ghostty_vt::Mode::FocusEvent) {
            let bytes: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.emit_input(bytes.to_vec(), false);
        }
        self.emit(TerminalEngineEvent::Focus(focused));
    }

    fn scroll(&mut self, delta_lines: i32) {
        let delta = isize::try_from(delta_lines).unwrap_or(0);
        if delta == 0 {
            return;
        }
        let before = self.view.viewport_y();
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ghostty_vt::ScrollViewport::Delta(delta));
        if self.view.viewport_y() == before {
            return;
        }
        self.refresh_hover();
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn scroll_to_bottom(&mut self) {
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ghostty_vt::ScrollViewport::Bottom);
        self.refresh_hover();
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn selection(&self) -> String {
        self.selecting.copied().to_owned()
    }

    fn serialize(&self) -> SerializedScreen {
        let terminal = self.view.terminal();
        let data = Formatter::new(terminal)
            .and_then(|mut formatter| {
                formatter.set_format(ghostty_vt::Format::Vt)?;
                formatter.set_extras(EXTRAS_ALL)?;
                formatter.format()
            })
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        SerializedScreen {
            cols: terminal.cols().unwrap_or(0),
            rows: terminal.rows().unwrap_or(0),
            data,
        }
    }

    fn screen(&self) -> &dyn Screen {
        &self.view
    }

    fn set_event_sink(&mut self, sink: Box<dyn FnMut(TerminalEvent) + Send>) {
        self.sink = Some(sink);
    }
}

#[cfg(test)]
mod tests {
    use gpu_renderer::CursorStyle;

    use super::*;
    use crate::{Rgba, Size, ThemePalette};

    fn backend() -> GhosttyBackend {
        let color = |v: u8| Rgba {
            r: v,
            g: v,
            b: v,
            a: 255,
        };
        let theme = ThemePalette {
            fg: color(220),
            bg: color(20),
            cursor: color(200),
            selection_bg: color(80),
            selection_fg: None,
            ansi: [color(100); 16],
        };
        GhosttyBackend::new(Size { cols: 20, rows: 4 }, theme).expect("backend")
    }

    fn inputs(backend: &mut GhosttyBackend) -> Vec<Vec<u8>> {
        backend
            .drain_events()
            .into_iter()
            .filter_map(|event| match event {
                TerminalEngineEvent::Input { bytes, .. } => Some(bytes),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn gt25_first_focus_gain_sends_focus_in() {
        let mut backend = backend();
        backend.write(b"\x1b[?1004h");
        backend.drain_events();

        backend.set_focus(true);
        assert_eq!(inputs(&mut backend), vec![b"\x1b[I".to_vec()]);
        backend.set_focus(true);
        assert!(inputs(&mut backend).is_empty());
        backend.set_focus(false);
        assert_eq!(inputs(&mut backend), vec![b"\x1b[O".to_vec()]);
        backend.set_focus(true);
        assert_eq!(inputs(&mut backend), vec![b"\x1b[I".to_vec()]);
    }

    #[test]
    fn gt25_unfocused_cursor_is_hollow() {
        let mut backend = backend();
        backend.write(b"hi");

        assert_eq!(
            backend.frame().expect("frame").cursor.style,
            CursorStyle::Hollow
        );
        backend.set_focus(true);
        assert_eq!(
            backend.frame().expect("frame").cursor.style,
            CursorStyle::Block
        );
        backend.set_focus(false);
        assert_eq!(
            backend.frame().expect("frame").cursor.style,
            CursorStyle::Hollow
        );
    }

    mod shift_tests;
}
