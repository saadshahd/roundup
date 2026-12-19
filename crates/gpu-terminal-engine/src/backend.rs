use std::collections::BTreeMap;

use ghostty_vt::{
    EXTRAS_ALL, Formatter, Key, KeyAction, KeyEncoder, KeyEvent, Mods, MouseAction, MouseButton,
    MouseEncoder, MouseEvent, OptionAsAlt, Paste, PointCoord, PointTag, ScrollViewport, Search,
    Terminal,
};
use gpu_terminal_host::contract::{
    PrintedLink, Screen, ScrollPlace, ScrollRange, SerializedScreen, Size, TerminalBackend,
    TerminalEvent, ThemePalette, TurnRow,
};
use gpu_terminal_host::links::{self, BundledSuffixes, GridCell, GridRow, SuffixSource};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::scroll_anchor;
use gpu_terminal_host::turns::SelectRange;

use crate::effects::{self, SchemeFlag, Signal, SignalQueue};
use crate::events::TerminalEngineEvent;
use crate::frame_bridge::FrameBridge;
use crate::screen_view::ScreenView;
use crate::turns_ux::SemanticTurnTracker;
use crate::{EngineError, FrameSnapshot, osc, theme};

const UNKNOWN_MAX_BYTES: usize = 4096;
const CELL_WIDTH_PX: u32 = 8;
const CELL_HEIGHT_PX: u32 = 16;
const SCROLLBACK_LINES: usize = 10_000;
const SCROLLBACK_MAX_BYTES: usize = 8 * 1024 * 1024;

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
    scheme: SchemeFlag,
    encoder: KeyEncoder,
    mouse: MouseEncoder,
    theme: ThemePalette,
    focused: bool,
    geometry: MouseGeometry,
    padding_px: [u32; 4],
    select_anchor: Option<PointCoord>,
    select_dragged: bool,
    suffixes: Box<dyn SuffixSource>,
    events: Vec<TerminalEngineEvent>,
    sink: Option<Box<dyn FnMut(TerminalEvent) + Send>>,
}

impl GhosttyBackend {
    pub fn new(size: Size, theme: ThemePalette) -> Result<Self, EngineError> {
        let mut terminal = Terminal::new(size.cols, size.rows, Some(SCROLLBACK_LINES))?;
        terminal.set_scrollback_bytes(SCROLLBACK_MAX_BYTES)?;
        terminal.resize(size.cols, size.rows, CELL_WIDTH_PX, CELL_HEIGHT_PX)?;
        let queue = SignalQueue::default();
        let scheme = SchemeFlag::new(theme::color_scheme(&theme));
        terminal.set_effects(effects::build(&queue, &scheme), UNKNOWN_MAX_BYTES)?;
        theme::apply(&mut terminal, &theme)?;
        Ok(Self {
            view: ScreenView::new(terminal),
            bridge: FrameBridge::new()?,
            tracker: SemanticTurnTracker::new(),
            pictures: Pictures::new(),
            queue,
            scheme,
            encoder: KeyEncoder::new()?,
            mouse: MouseEncoder::new()?,
            theme,
            focused: true,
            geometry: MouseGeometry {
                screen_width: u32::from(size.cols.max(1)) * CELL_WIDTH_PX,
                screen_height: u32::from(size.rows.max(1)) * CELL_HEIGHT_PX,
                cell_width: CELL_WIDTH_PX,
                cell_height: CELL_HEIGHT_PX,
            },
            padding_px: [0; 4],
            select_anchor: None,
            select_dragged: false,
            suffixes: Box::new(BundledSuffixes),
            events: Vec::new(),
            sink: None,
        })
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
                Signal::Clipboard(write) => self.emit(TerminalEngineEvent::ClipboardWrite(write)),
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
        self.emit_input(bytes, true);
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
                self.emit_input(bytes.as_bytes().to_vec(), true);
                true
            }
            None => false,
        }
    }

    pub fn commit_text(&mut self, text: &str) {
        self.emit_input(text.as_bytes().to_vec(), true);
    }

    pub fn paste(&mut self, text: &str) -> Result<bool, EngineError> {
        if text.is_empty() {
            return Ok(true);
        }
        let accepted = self.view.terminal_mut().paste(&Paste::text(text))?;
        self.settle_replies(true);
        Ok(accepted)
    }

    pub(crate) fn theme(&self) -> &ThemePalette {
        &self.theme
    }

    pub(crate) fn set_pixel_geometry(&mut self, geometry: MouseGeometry) {
        self.geometry = geometry;
        if let (Ok(cols), Ok(rows)) = (self.view.terminal().cols(), self.view.terminal().rows()) {
            let _ = self.view.terminal_mut().resize(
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

    pub(crate) fn reset(&mut self) {
        let _ = self.view.terminal_mut().set_selection(None);
        self.view.terminal_mut().vt_write(b"\x1bc");
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Bottom);
        self.tracker = SemanticTurnTracker::new();
        self.pictures = Pictures::new();
        self.select_anchor = None;
        self.select_dragged = false;
        self.settle();
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    pub(crate) fn is_at_bottom(&self) -> bool {
        self.view.viewport_y() >= self.view.base_y()
    }

    pub(crate) fn is_mouse_tracking(&self) -> bool {
        self.view.terminal().mouse_tracking().unwrap_or(false)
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
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ScrollViewport::Row(target));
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
        let mut event = KeyEvent::new()?;
        event.action(action).key(key).mods(mods);
        if let Some(cp) = unshifted_codepoint {
            event.unshifted_codepoint(cp);
        }
        if let Some(text) = text {
            event.text(text);
        }
        let bytes = self.encoder.encode(&event)?;
        self.emit_input(bytes, true);
        Ok(self.drain_events())
    }

    pub(crate) fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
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
            let any_pressed = match action {
                MouseAction::Press => {
                    button.is_some()
                        && !matches!(button, Some(MouseButton::Four | MouseButton::Five))
                }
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
            self.emit_input(bytes, true);
            return Ok(self.drain_events());
        }

        let term_x = x_px - (self.padding_px[0] as f32);
        let term_y = y_px - (self.padding_px[1] as f32);
        if action == MouseAction::Press
            && button == Some(MouseButton::Left)
            && term_x >= 0.0
            && term_y >= 0.0
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let col = (term_x / (self.geometry.cell_width.max(1) as f32)).floor() as usize;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let row = (term_y / (self.geometry.cell_height.max(1) as f32)).floor() as usize;
            if let Some(printed) = self.link_at(col, row) {
                self.emit(TerminalEngineEvent::Link(printed));
            }
        }
        Ok(self.drain_events())
    }

    pub(crate) fn begin_selection(&mut self, x_px: f32, y_px: f32, click_count: isize) {
        if self.is_mouse_tracking() {
            return;
        }
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return;
        };
        self.select_dragged = false;
        let selection = match click_count {
            2 => self
                .view
                .terminal()
                .select_word_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
            3 => self
                .view
                .terminal()
                .select_line_at(PointTag::Screen, coord)
                .ok()
                .flatten(),
            _ => {
                self.select_anchor = Some(coord);
                let _ = self.view.terminal_mut().set_selection(None);
                None
            }
        };
        if let Some(selection) = selection {
            let _ = self.view.terminal_mut().set_selection(Some(&selection));
        }
    }

    pub(crate) fn extend_selection(&mut self, x_px: f32, y_px: f32) {
        let Some(anchor) = self.select_anchor else {
            return;
        };
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return;
        };
        if !self.select_dragged && coord == anchor {
            return;
        }
        self.select_dragged = true;
        if let Ok(selection) = self.view.terminal().select_range(
            PointTag::Screen,
            anchor,
            PointTag::Screen,
            coord,
            false,
        ) {
            let _ = self.view.terminal_mut().set_selection(Some(&selection));
        }
    }

    pub(crate) fn end_selection(&mut self) {
        self.select_anchor = None;
        self.select_dragged = false;
    }

    fn viewport_coord(&self, x_px: f32, y_px: f32) -> Option<PointCoord> {
        let cols = self.view.cols();
        let rows = self.view.rows();
        let term_x = x_px - (self.padding_px[0] as f32);
        let term_y = y_px - (self.padding_px[1] as f32);
        if term_x < 0.0 || term_y < 0.0 || cols == 0 || rows == 0 {
            return None;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let col =
            ((term_x / (self.geometry.cell_width.max(1) as f32)).floor() as usize).min(cols - 1);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let row =
            ((term_y / (self.geometry.cell_height.max(1) as f32)).floor() as usize).min(rows - 1);
        Some(PointCoord {
            x: u16::try_from(col).unwrap_or(u16::MAX),
            y: u32::try_from(self.view.viewport_y().saturating_add(row)).unwrap_or(u32::MAX),
        })
    }

    fn link_at(&self, col: usize, row: usize) -> Option<PrintedLink> {
        let cols = self.view.cols();
        let rows = self.view.rows();
        if col >= cols || row >= rows {
            return None;
        }
        if let (Ok(x), Ok(y)) = (u16::try_from(col), u32::try_from(row))
            && let Ok(Some(uri)) = self
                .view
                .terminal()
                .hyperlink_at(PointTag::Viewport, PointCoord { x, y })
            && !uri.is_empty()
        {
            return Some(PrintedLink::Url { url: uri });
        }
        let abs_row = self.view.viewport_y().saturating_add(row);
        let mut start = abs_row;
        while start > 0 && self.view.is_wrapped(start) {
            start -= 1;
        }
        let total = self.view.terminal().total_rows().unwrap_or(0);
        let mut end = abs_row;
        while end + 1 < total && self.view.is_wrapped(end + 1) {
            end += 1;
        }
        let mut grid_rows = Vec::with_capacity(end.saturating_sub(start) + 1);
        for r in start..=end {
            let line = self.view.line_full(r).unwrap_or_default();
            let mut cells: Vec<GridCell> = line
                .chars()
                .take(cols)
                .map(|ch| GridCell { ch, width: 1 })
                .collect();
            cells.resize(cols, GridCell { ch: ' ', width: 1 });
            grid_rows.push(GridRow {
                row: r,
                wrapped: r > start && self.view.is_wrapped(r),
                cells,
            });
        }
        let local_row = abs_row.saturating_sub(start);
        let logical = links::logical_line(&grid_rows, local_row)?;
        links::link_at(&logical, cols, col, abs_row, true, self.suffixes.as_ref())
    }

    pub fn set_preedit(&mut self, text: &str) {
        self.bridge.set_preedit(text);
    }

    pub(crate) fn invalidate_bridge(&mut self) {
        self.bridge.invalidate();
    }

    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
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
            let _ = self.view.terminal_mut().set_selection(Some(&sel));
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
        self.view.terminal_mut()
    }

    pub fn frame(&mut self) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        self.bridge
            .snapshot(self.view.terminal_mut(), &theme, &self.tracker)
    }

    pub(crate) fn frame_with(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        bridge.snapshot(self.view.terminal_mut(), &theme, &self.tracker)
    }

    pub(crate) fn frame_with_gutter(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        bridge.snapshot_with_gutter(self.view.terminal_mut(), &theme, &self.tracker)
    }

    pub fn drain_events(&mut self) -> Vec<TerminalEngineEvent> {
        std::mem::take(&mut self.events)
    }
}

impl TerminalBackend for GhosttyBackend {
    fn write(&mut self, bytes: &[u8]) {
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
        self.emit(TerminalEngineEvent::Frame);
    }

    fn resize(&mut self, size: Size) {
        let _ =
            self.view
                .terminal_mut()
                .resize(size.cols, size.rows, CELL_WIDTH_PX, CELL_HEIGHT_PX);
        self.settle();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_theme(&mut self, theme: ThemePalette) {
        self.scheme.set(theme::color_scheme(&theme));
        let _ = theme::apply(self.view.terminal_mut(), &theme);
        self.theme = theme;
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_font(&mut self, _family: String, _size: f32, _line_height: f32) {
        self.emit(TerminalEngineEvent::Frame);
    }

    fn set_focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        let reporting = self
            .view
            .terminal()
            .mode(ghostty_vt::Mode::FocusEvent)
            .unwrap_or(false);
        if reporting {
            let bytes: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.emit_input(bytes.to_vec(), false);
        }
        self.emit(TerminalEngineEvent::Focus(focused));
    }

    fn scroll(&mut self, delta_lines: i32) {
        let delta = isize::try_from(delta_lines).unwrap_or(0);
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ghostty_vt::ScrollViewport::Delta(delta));
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn scroll_to_bottom(&mut self) {
        let _ = self
            .view
            .terminal_mut()
            .scroll_viewport(ghostty_vt::ScrollViewport::Bottom);
        self.emit_scroll();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn find(&mut self, query: &str, backwards: bool) -> bool {
        let found = {
            let Ok(mut search) = Search::new(self.view.terminal_mut()) else {
                return false;
            };
            if search.set_needle(Some(query.as_bytes())).is_err() || search.run().is_err() {
                return false;
            }
            if backwards {
                search.select_prev()
            } else {
                search.select_next()
            }
            .ok()
            .flatten()
        };
        match found {
            Some(selection) => {
                let _ = self.view.terminal_mut().set_selection(Some(&selection));
                self.emit(TerminalEngineEvent::Frame);
                true
            }
            None => false,
        }
    }

    fn selection(&self) -> String {
        let terminal = self.view.terminal();
        let Ok(Some(selection)) = terminal.selection() else {
            return String::new();
        };
        let Ok(mut formatter) = Formatter::new(terminal) else {
            return String::new();
        };
        if formatter.set_selection(Some(&selection)).is_err() {
            return String::new();
        }
        formatter
            .format()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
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
