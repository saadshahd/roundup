use ghostty_vt::{
    EXTRAS_ALL, Formatter, Key, KeyAction, KeyEncoder, KeyEvent, Mods, MouseAction, MouseButton,
    MouseEncoder, MouseEvent, Paste, Search, Terminal,
};
use gpu_terminal_host::contract::{
    Screen, ScrollRange, SerializedScreen, Size, TerminalBackend, TerminalEvent, ThemePalette,
    TurnRow,
};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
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
    queue: SignalQueue,
    scheme: SchemeFlag,
    encoder: KeyEncoder,
    mouse: MouseEncoder,
    theme: ThemePalette,
    focused: bool,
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
            queue,
            scheme,
            encoder: KeyEncoder::new()?,
            mouse: MouseEncoder::new()?,
            theme,
            focused: true,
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
        for signal in self.queue.drain() {
            match signal {
                Signal::Reply(bytes) => {
                    if osc::forwards_reply(&bytes) {
                        self.emit_input(bytes, false);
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
        let accepted = self.view.terminal_mut().paste(&Paste::text(text))?;
        self.settle();
        Ok(accepted)
    }

    pub fn toggle_turn_fold(&mut self, turn_index: usize) -> bool {
        self.tracker.toggle_turn_fold(turn_index)
    }

    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        self.tracker
            .select_turn(index, extend, self.view.terminal())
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
