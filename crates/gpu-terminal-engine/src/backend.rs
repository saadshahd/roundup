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
use gpu_terminal_host::links::{BundledSuffixes, SuffixSource};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::scroll_anchor;
use gpu_terminal_host::turns::SelectRange;

use crate::effects::{self, SchemeFlag, Signal, SignalQueue};
use crate::events::{LinkHover, TerminalEngineEvent};
use crate::frame_bridge::FrameBridge;
use crate::link_hit::LinkHit;
use crate::link_hit::RowCache;
use crate::screen_view::ScreenView;
use crate::shift;
use crate::turns_ux::SemanticTurnTracker;
use crate::{EngineError, FrameSnapshot, osc, theme};
use gpu_renderer::CursorStyle;

const UNKNOWN_MAX_BYTES: usize = 4096;
const CELL_WIDTH_PX: u32 = 8;
const CELL_HEIGHT_PX: u32 = 16;
const SCROLLBACK_LINES: usize = 10_000;
const SCROLLBACK_MAX_BYTES: usize = 8 * 1024 * 1024;
const LINK_DRAG_THRESHOLD_CSS_PX: f32 = 3.0;

struct PressedLink {
    link: PrintedLink,
    press_x_px: f32,
    press_y_px: f32,
    anchor: Option<PointCoord>,
    mouse_tracking: bool,
    dragged: bool,
}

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
    dpr: f32,
    padding_px: [u32; 4],
    select_anchor: Option<PointCoord>,
    select_origin: Option<PointCoord>,
    select_dragged: bool,
    pressed_link: Option<PressedLink>,
    hover_px: Option<(f32, f32)>,
    hovered_link: Option<LinkHover>,
    link_rows: RowCache,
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
            focused: false,
            geometry: MouseGeometry {
                screen_width: u32::from(size.cols.max(1)) * CELL_WIDTH_PX,
                screen_height: u32::from(size.rows.max(1)) * CELL_HEIGHT_PX,
                cell_width: CELL_WIDTH_PX,
                cell_height: CELL_HEIGHT_PX,
            },
            dpr: 1.0,
            padding_px: [0; 4],
            select_anchor: None,
            select_origin: None,
            select_dragged: false,
            pressed_link: None,
            hover_px: None,
            hovered_link: None,
            link_rows: RowCache::default(),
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
        let _ = self.mutate_terminal().set_selection(None);
        self.mutate_terminal().vt_write(b"\x1bc");
        let _ = self
            .mutate_terminal()
            .scroll_viewport(ScrollViewport::Bottom);
        self.tracker = SemanticTurnTracker::new();
        self.pictures = Pictures::new();
        self.select_anchor = None;
        self.select_origin = None;
        self.select_dragged = false;
        self.pressed_link = None;
        self.settle();
        self.refresh_hover();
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
        let mut event = KeyEvent::new()?;
        event.action(action).key(key).mods(mods);
        if let Some(cp) = unshifted_codepoint {
            if shift::consumes_shift(mods, text) {
                event.unshifted_codepoint(shift::unshift(cp));
                event.consumed_mods(ghostty_vt::GHOSTTY_MODS_SHIFT);
            } else {
                event.unshifted_codepoint(cp);
            }
        }
        if let Some(text) = text {
            event.text(text);
        }
        let bytes = self.encoder.encode(&event)?;
        self.emit_input(bytes, true);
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

    fn refresh_hover(&mut self) {
        let next = self
            .hover_px
            .and_then(|(x, y)| self.cell_at_px(x, y))
            .and_then(|(col, row)| self.link_hit_at(col, row))
            .map(|hit| hit.hover)
            .filter(|hover| !hover.segments.is_empty());
        self.set_hovered_link(next);
    }

    pub(crate) fn clear_hover(&mut self) -> Vec<TerminalEngineEvent> {
        self.hover_px = None;
        self.set_hovered_link(None);
        self.drain_events()
    }

    pub(crate) fn reset_pointer(&mut self) -> Vec<TerminalEngineEvent> {
        self.pressed_link = None;
        self.select_anchor = None;
        self.select_dragged = false;
        self.drain_events()
    }

    fn select_at_px(&mut self, x_px: f32, y_px: f32, click_count: isize) {
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return;
        };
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
            _ => None,
        };
        if let Some(selection) = selection {
            let _ = self.mutate_terminal().set_selection(Some(&selection));
        }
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
        let link_mods_allowed =
            (mods & (ghostty_vt::GHOSTTY_MODS_CTRL | ghostty_vt::GHOSTTY_MODS_ALT)) == 0;
        let cell_hit = self.cell_at_px(x_px, y_px);

        if action == MouseAction::Motion {
            self.hover_px = Some((x_px, y_px));
            if button.is_none() {
                self.refresh_hover();
            }
        }

        if action == MouseAction::Press && button == Some(MouseButton::Left) {
            self.pressed_link = None;
            if link_mods_allowed
                && let Some((col, row)) = cell_hit
                && let Some(hit) = self.link_hit_at(col, row)
            {
                let mouse_tracking = self.is_mouse_tracking();
                let multi_click = click_count > 1;
                if mouse_tracking {
                    if multi_click {
                        self.select_at_px(x_px, y_px, click_count);
                    } else {
                        let _ = self.mutate_terminal().set_selection(None);
                    }
                }
                self.pressed_link = Some(PressedLink {
                    link: hit.printed,
                    press_x_px: x_px,
                    press_y_px: y_px,
                    anchor: self.viewport_coord(x_px, y_px),
                    mouse_tracking,
                    dragged: multi_click,
                });
                if mouse_tracking {
                    return Ok(self.drain_events());
                }
                return Ok(self.drain_events());
            }
        }

        if action == MouseAction::Motion
            && button == Some(MouseButton::Left)
            && let Some(pressed) = self.pressed_link.as_mut()
        {
            let threshold = LINK_DRAG_THRESHOLD_CSS_PX * self.dpr.max(1.0);
            let moved = (x_px - pressed.press_x_px).hypot(y_px - pressed.press_y_px) > threshold;
            if moved || self.select_dragged {
                pressed.dragged = true;
            }
            if pressed.mouse_tracking {
                if pressed.dragged
                    && let (Some(anchor), Some(coord)) =
                        (pressed.anchor, self.viewport_coord(x_px, y_px))
                    && let Ok(selection) = self.view.terminal().select_range(
                        PointTag::Screen,
                        anchor,
                        PointTag::Screen,
                        coord,
                        false,
                    )
                {
                    let _ = self.mutate_terminal().set_selection(Some(&selection));
                }
                return Ok(self.drain_events());
            }
            return Ok(self.drain_events());
        }

        if action == MouseAction::Release
            && button == Some(MouseButton::Left)
            && let Some(pressed) = self.pressed_link.take()
        {
            let has_selection = !self.selection().is_empty();
            if !pressed.dragged
                && click_count <= 1
                && !has_selection
                && link_mods_allowed
                && let Some((col, row)) = cell_hit
                && self
                    .link_hit_at(col, row)
                    .is_some_and(|current| current.printed == pressed.link)
            {
                self.emit(TerminalEngineEvent::Link(pressed.link));
            }
            if pressed.mouse_tracking {
                return Ok(self.drain_events());
            }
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

    pub(crate) fn begin_selection(&mut self, x_px: f32, y_px: f32, click_count: isize, mods: Mods) {
        if self.is_mouse_tracking() {
            return;
        }
        let Some(coord) = self.viewport_coord(x_px, y_px) else {
            return;
        };
        if click_count == 1
            && mods & ghostty_vt::GHOSTTY_MODS_SHIFT != 0
            && let Some(origin) = self.select_origin
            && matches!(self.view.terminal().selection(), Ok(Some(_)))
        {
            self.select_anchor = Some(origin);
            self.select_dragged = true;
            self.extend_selection(x_px, y_px);
            return;
        }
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
                self.select_origin = Some(coord);
                let _ = self.mutate_terminal().set_selection(None);
                None
            }
        };
        if let Some(selection) = selection {
            let _ = self.mutate_terminal().set_selection(Some(&selection));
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
            let _ = self.mutate_terminal().set_selection(Some(&selection));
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

    fn link_hit_at(&self, col: usize, row: usize) -> Option<LinkHit> {
        crate::link_hit::link_hit_at(
            &self.view,
            col,
            row,
            self.suffixes.as_ref(),
            &self.link_rows,
        )
    }

    pub fn set_preedit(&mut self, text: &str) {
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
            let _ = self.mutate_terminal().set_selection(Some(&sel));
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

    pub fn frame(&mut self) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot = self
            .bridge
            .snapshot(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }

    fn unfocused_cursor_hollow(&self, mut snapshot: FrameSnapshot) -> FrameSnapshot {
        if !self.focused {
            snapshot.cursor.style = CursorStyle::Hollow;
        }
        snapshot
    }

    pub(crate) fn frame_with(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot = bridge.snapshot(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }

    pub(crate) fn frame_with_gutter(
        &mut self,
        bridge: &mut FrameBridge,
    ) -> Result<FrameSnapshot, EngineError> {
        let theme = theme::renderer_theme(&self.theme);
        let snapshot =
            bridge.snapshot_with_gutter(self.view.terminal_mut(), &theme, &self.tracker)?;
        Ok(self.unfocused_cursor_hollow(snapshot))
    }

    pub fn drain_events(&mut self) -> Vec<TerminalEngineEvent> {
        std::mem::take(&mut self.events)
    }
}

impl TerminalBackend for GhosttyBackend {
    fn write(&mut self, bytes: &[u8]) {
        self.content_changed();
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
        self.refresh_hover();
        self.emit(TerminalEngineEvent::Frame);
    }

    fn resize(&mut self, size: Size) {
        let _ = self
            .mutate_terminal()
            .resize(size.cols, size.rows, CELL_WIDTH_PX, CELL_HEIGHT_PX);
        self.settle();
        self.refresh_hover();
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

    fn find(&mut self, query: &str, backwards: bool) -> bool {
        let found = {
            let Ok(mut search) = Search::new(self.mutate_terminal()) else {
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
                let _ = self.mutate_terminal().set_selection(Some(&selection));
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

#[cfg(test)]
mod tests {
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
