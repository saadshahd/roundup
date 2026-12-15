//! `GhosttyBackend`: fuses `ghostty_vt::Terminal` with `gpu_terminal_host` protocol state.

use std::sync::{Arc, Mutex};

use ghostty_vt::{
    ClipboardLocation, ClipboardWriteResult, ColorScheme, CursorPos, EXTRA_CURSOR, EXTRA_HYPERLINK,
    EXTRA_MODES, EXTRA_PWD, EXTRA_STYLE, Effects, Format, Formatter, Key, KeyAction, KeyEncoder,
    KeyEvent, Mode, Mods, MouseAction, MouseButton, MouseEncoder, MouseEvent, Paste, PasteSource,
    PointCoord, PointTag, ProgramStatus, ProgramStatusKind, ProgramStatusState, Rgb, ScrollViewport,
    Search, SemanticPromptEvent, SemanticPromptKind, Terminal, UnknownKind, UnknownSequence, Wide,
};
use gpu_terminal_host::contract::{
    PlayLineMatch, PrintedLink, Rgba, Screen, ScrollPlace, ScrollRange, SerializedScreen, Size,
    TerminalBackend, TerminalEvent, ThemePalette, TurnRow, ViewRows,
};
use gpu_terminal_host::daemon_replies::{self, Reply, TerminalQuery};
use gpu_terminal_host::links::{self, GridCell, GridRow, NoSuffixes, SuffixSource};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::play_lines;
use gpu_terminal_host::scroll_anchor;
use gpu_terminal_host::turns::{SelectRange, Turns};
use gpu_renderer::FontConfig;
use serde::{Deserialize, Serialize};

use crate::EngineError;
use crate::frame_bridge::default_theme_palette;

const UNKNOWN_SEQ_MAX_BYTES: usize = 64 * 1024;
const DEFAULT_SCROLLBACK_LINES: usize = 10_000;

/// Program status report parsed from OSC 7501.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramStatusEvent {
    pub state: String,
    pub kind: String,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

impl From<ProgramStatus> for ProgramStatusEvent {
    fn from(status: ProgramStatus) -> Self {
        let state = match status.state {
            ProgramStatusState::Idle => "idle",
            ProgramStatusState::Working => "working",
            ProgramStatusState::Done => "done",
            ProgramStatusState::Blocked => "blocked",
            ProgramStatusState::Error => "error",
            ProgramStatusState::Clear => "clear",
        };
        let kind = match status.kind {
            ProgramStatusKind::None => "none",
            ProgramStatusKind::Permission => "permission",
            ProgramStatusKind::Question => "question",
            ProgramStatusKind::Auth => "auth",
        };
        Self {
            state: state.to_owned(),
            kind: kind.to_owned(),
            progress: status.progress,
            id: status.id,
            app: status.app,
            title: status.title,
            message: status.message,
        }
    }
}

/// Clipboard write request raised by OSC 52 / OSC 5522.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardWriteEvent {
    pub location: String,
    pub mime: String,
    pub data: Vec<u8>,
}

/// High-level events emitted by the native GPU terminal engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TerminalEngineEvent {
    Input {
        bytes: Vec<u8>,
        user_input: bool,
    },
    Link(PrintedLink),
    Frame,
    Rows(ViewRows),
    Scroll(ScrollRange),
    Focus(bool),
    Title(String),
    Pwd(String),
    ProgramStatus(ProgramStatusEvent),
    ClipboardWrite(ClipboardWriteEvent),
}

impl TerminalEngineEvent {
    /// Convert into a frozen Wave 1 `gpu_terminal_host::contract::TerminalEvent`, if applicable.
    #[must_use]
    pub fn to_host_event(&self) -> Option<TerminalEvent> {
        match self {
            Self::Input { bytes, user_input } => Some(TerminalEvent::Input {
                bytes: bytes.clone(),
                user_input: *user_input,
            }),
            Self::Link(printed) => Some(TerminalEvent::Link {
                printed: printed.clone(),
            }),
            Self::Frame => Some(TerminalEvent::Frame),
            Self::Rows(rows) => Some(TerminalEvent::Rows(*rows)),
            Self::Scroll(_) => Some(TerminalEvent::Scroll),
            Self::Focus(focused) => Some(TerminalEvent::Focus(*focused)),
            Self::Title(_)
            | Self::Pwd(_)
            | Self::ProgramStatus(_)
            | Self::ClipboardWrite(_) => None,
        }
    }
}

type ClipboardReadProvider =
    Arc<dyn Fn(&[String]) -> Option<Vec<(String, Vec<u8>)>> + Send + Sync>;

struct EffectsBuffer {
    pty_replies: Vec<(Vec<u8>, bool)>,
    titles: Vec<String>,
    pwds: Vec<String>,
    semantic_prompts: Vec<SemanticPromptEvent>,
    program_statuses: Vec<ProgramStatus>,
    unknown_sequences: Vec<UnknownSequence>,
    clipboard_writes: Vec<ClipboardWriteEvent>,
    clipboard_read_provider: Option<ClipboardReadProvider>,
    color_scheme: ColorScheme,
    in_paste: bool,
}

impl Default for EffectsBuffer {
    fn default() -> Self {
        Self {
            pty_replies: Vec::new(),
            titles: Vec::new(),
            pwds: Vec::new(),
            semantic_prompts: Vec::new(),
            program_statuses: Vec::new(),
            unknown_sequences: Vec::new(),
            clipboard_writes: Vec::new(),
            clipboard_read_provider: None,
            color_scheme: ColorScheme::Dark,
            in_paste: false,
        }
    }
}

struct SearchCursor {
    query: String,
    index: usize,
}

/// Safe Rust VT + protocol backend backed by `ghostty_vt::Terminal` and `gpu_terminal_host`.
pub struct GhosttyBackend {
    terminal: Terminal,
    effects_bus: Arc<Mutex<EffectsBuffer>>,
    turns: Turns,
    pictures: Pictures,
    key_encoder: KeyEncoder,
    mouse_encoder: MouseEncoder,
    theme: ThemePalette,
    font: FontConfig,
    focused: bool,
    cell_width_px: u32,
    cell_height_px: u32,
    surface_width_px: u32,
    surface_height_px: u32,
    last_title: String,
    last_pwd: String,
    last_status: Option<ProgramStatusEvent>,
    last_clipboard_write: Option<ClipboardWriteEvent>,
    search_cursor: Option<SearchCursor>,
    selected_turn_range: Option<SelectRange>,
    pending_events: Vec<TerminalEngineEvent>,
    event_sink: Option<Box<dyn FnMut(TerminalEvent) + Send>>,
    suffix_source: Box<dyn SuffixSource>,
    object_links: bool,
    in_osc: bool,
    pending_esc: bool,
}

impl GhosttyBackend {
    /// Create a new `GhosttyBackend` with default scrollback (10,000 lines) and all Effects wired.
    pub fn new(cols: u16, rows: u16) -> Result<Self, EngineError> {
        Self::with_scrollback(cols, rows, Some(DEFAULT_SCROLLBACK_LINES))
    }

    /// Create a new `GhosttyBackend` with an explicit scrollback line limit.
    pub fn with_scrollback(
        cols: u16,
        rows: u16,
        scrollback_lines: Option<usize>,
    ) -> Result<Self, EngineError> {
        let mut terminal = Terminal::new(cols.max(2), rows.max(1), scrollback_lines)?;
        // Enable Unicode grapheme clustering so ZWJ emoji and combining marks stay intact.
        let _ = terminal.set_mode(Mode::GraphemeCluster, true);

        let effects_bus = Arc::new(Mutex::new(EffectsBuffer::default()));
        let effects = build_effects(Arc::clone(&effects_bus));
        terminal.set_effects(effects, UNKNOWN_SEQ_MAX_BYTES)?;

        let theme = default_theme_palette();
        apply_terminal_theme(&mut terminal, &theme);
        if let Ok(mut guard) = effects_bus.lock() {
            guard.color_scheme = color_scheme_for_bg(theme.bg);
        }

        let key_encoder = KeyEncoder::new()?;
        let mouse_encoder = MouseEncoder::new()?;

        Ok(Self {
            terminal,
            effects_bus,
            turns: Turns::new(),
            pictures: Pictures::new(),
            key_encoder,
            mouse_encoder,
            theme,
            font: FontConfig::default(),
            focused: true,
            cell_width_px: 16,
            cell_height_px: 34,
            surface_width_px: u32::from(cols.max(2)).saturating_mul(16),
            surface_height_px: u32::from(rows.max(1)).saturating_mul(34),
            last_title: String::new(),
            last_pwd: String::new(),
            last_status: None,
            last_clipboard_write: None,
            search_cursor: None,
            selected_turn_range: None,
            pending_events: Vec::new(),
            event_sink: None,
            suffix_source: Box::new(NoSuffixes),
            object_links: true,
            in_osc: false,
            pending_esc: false,
        })
    }

    /// Borrow the underlying `ghostty_vt::Terminal` (read-only).
    #[must_use]
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    /// Mutably borrow the underlying `ghostty_vt::Terminal`.
    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Configure a provider that answers OSC 52 `?` / OSC 5522 clipboard reads.
    pub fn set_clipboard_read_provider(&mut self, provider: Option<ClipboardReadProvider>) {
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.clipboard_read_provider = provider;
        }
    }

    /// Configure the public-suffix list used for bare-domain link detection (U365b).
    pub fn set_suffix_source(&mut self, source: Box<dyn SuffixSource>) {
        self.suffix_source = source;
    }

    /// Enable or disable `roundup://` object links (default: enabled).
    pub fn set_object_links(&mut self, enabled: bool) {
        self.object_links = enabled;
    }

    /// Update cell and surface pixel dimensions for Kitty graphics and mouse encoding.
    pub fn set_pixel_geometry(
        &mut self,
        surface_width_px: u32,
        surface_height_px: u32,
        cell_width_px: u32,
        cell_height_px: u32,
    ) {
        self.surface_width_px = surface_width_px.max(1);
        self.surface_height_px = surface_height_px.max(1);
        self.cell_width_px = cell_width_px.max(1);
        self.cell_height_px = cell_height_px.max(1);
    }

    /// Current theme palette.
    #[must_use]
    pub fn theme(&self) -> &ThemePalette {
        &self.theme
    }

    /// Current font configuration.
    #[must_use]
    pub fn font(&self) -> &FontConfig {
        &self.font
    }

    /// Whether the terminal currently holds keyboard focus.
    #[must_use]
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// Latest window title set by OSC 0/2.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.last_title
    }

    /// Latest decoded working directory set by OSC 7.
    #[must_use]
    pub fn pwd(&self) -> &str {
        &self.last_pwd
    }

    /// Latest program status set by OSC 7501.
    #[must_use]
    pub fn program_status(&self) -> Option<&ProgramStatusEvent> {
        self.last_status.as_ref()
    }

    /// Latest clipboard write emitted by OSC 52 / OSC 5522.
    #[must_use]
    pub fn last_clipboard_write(&self) -> Option<&ClipboardWriteEvent> {
        self.last_clipboard_write.as_ref()
    }

    /// Active OSC 7503 pictures table.
    #[must_use]
    pub fn pictures(&self) -> &Pictures {
        &self.pictures
    }

    /// Resolve a picture id registered by OSC 7503.
    #[must_use]
    pub fn resolve_picture_path(&self, id: &str) -> Option<&str> {
        self.pictures.resolve_picture_path(id)
    }

    /// Current selected turn row range, if a turn is selected.
    #[must_use]
    pub fn selected_turn_range(&self) -> Option<SelectRange> {
        self.selected_turn_range
    }

    /// Drain all queued `TerminalEngineEvent`s produced since the last drain.
    pub fn drain_events(&mut self) -> Vec<TerminalEngineEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Write raw VT bytes and immediately return all resulting `TerminalEngineEvent`s.
    pub fn write_and_collect(&mut self, bytes: &[u8]) -> Vec<TerminalEngineEvent> {
        self.write(bytes);
        self.drain_events()
    }

    /// Resize the grid (preserving pixel cell size for Kitty graphics & size reports).
    pub fn resize_grid(&mut self, cols: u16, rows: u16) -> Result<(), EngineError> {
        let c = cols.max(2);
        let r = rows.max(1);
        self.terminal
            .resize(c, r, self.cell_width_px, self.cell_height_px)?;
        Ok(())
    }

    /// Return all tracked OSC 133 command turns, oldest first.
    #[must_use]
    pub fn turns(&self) -> Vec<TurnRow> {
        self.turns.rows(self)
    }

    /// Select Turn `index` (or extend from the anchor turn) and install it as active selection.
    pub fn select_turn(&mut self, index: usize, extend: bool) -> Option<SelectRange> {
        let screen_view = TerminalScreenView {
            terminal: &self.terminal,
        };
        let range = self.turns.select_turn(index, extend, &screen_view)?;
        let cols = self.terminal.cols().unwrap_or(80);
        let end_x = cols.saturating_sub(1);
        if let (Ok(start_y), Ok(end_y)) = (
            u32::try_from(range.first_row),
            u32::try_from(range.last_row),
        ) && let Ok(sel) = self.terminal.select_range(
            PointTag::Screen,
            PointCoord { x: 0, y: start_y },
            PointTag::Screen,
            PointCoord { x: end_x, y: end_y },
            false,
        ) {
            let _ = self.terminal.set_selection(Some(&sel));
        }
        self.selected_turn_range = Some(range);
        Some(range)
    }

    /// Find matching printed command lines in the current viewport (U7889a).
    #[must_use]
    pub fn play_lines(&self, printed: &[String]) -> Vec<PlayLineMatch> {
        play_lines::play_lines(self, printed)
    }

    /// Current scrolled-up viewport place, or `None` when pinned at the bottom (U9272a-c).
    #[must_use]
    pub fn scroll_place(&self) -> Option<ScrollPlace> {
        scroll_anchor::read_scroll_place(self.base_y(), self.viewport_y(), |row| {
            self.line_trimmed(row)
        })
    }

    /// Restore a saved scroll place by matching its anchor row text (U9272a-c).
    pub fn restore_scroll(&mut self, place: &ScrollPlace) -> Vec<TerminalEngineEvent> {
        let target = scroll_anchor::resolve_scroll_line(self.base_y(), place, |row| {
            self.line_trimmed(row)
        });
        let _ = self.terminal.scroll_viewport(ScrollViewport::Row(target));
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
        self.drain_events()
    }

    /// Current virtual scrollbar range in rows.
    #[must_use]
    pub fn scroll_range(&self) -> ScrollRange {
        let sb = self.terminal.scrollbar().unwrap_or(ghostty_vt::Scrollbar {
            total: u64::from(self.terminal.rows().unwrap_or(24)),
            offset: 0,
            len: u64::from(self.terminal.rows().unwrap_or(24)),
        });
        ScrollRange {
            visible_rows: usize::try_from(sb.len).unwrap_or(0),
            total_rows: usize::try_from(sb.total).unwrap_or(0),
        }
    }

    /// Hit-test a printed URL, `roundup://` link, file path, or OSC 8 hyperlink at viewport `(col, row)`.
    #[must_use]
    pub fn link_at(&self, col: usize, row: usize) -> Option<PrintedLink> {
        let cols = self.cols();
        let rows = self.rows();
        if col >= cols || row >= rows {
            return None;
        }

        // 1. Explicit OSC 8 hyperlink on the clicked cell takes priority.
        if let (Ok(x), Ok(y)) = (u16::try_from(col), u32::try_from(row))
            && let Ok(Some(uri)) = self
                .terminal
                .hyperlink_at(PointTag::Viewport, PointCoord { x, y })
            && !uri.is_empty()
        {
            return Some(PrintedLink::Url { url: uri });
        }

        // 2. Fallback to U365 printed link / file path detection across wrapped rows.
        let abs_row = self.viewport_y().saturating_add(row);
        let total = self.terminal.total_rows().unwrap_or(0);
        if abs_row >= total {
            return None;
        }

        let mut first_abs = abs_row;
        while first_abs > 0 && self.is_wrapped(first_abs) {
            first_abs = first_abs.saturating_sub(1);
        }

        let mut last_abs = abs_row;
        while last_abs.saturating_add(1) < total && self.is_wrapped(last_abs.saturating_add(1)) {
            last_abs = last_abs.saturating_add(1);
        }

        let mut grid_rows = Vec::with_capacity(last_abs.saturating_sub(first_abs).saturating_add(1));
        for r in first_abs..=last_abs {
            let cells = self.read_grid_row_cells(r);
            grid_rows.push(GridRow {
                row: r,
                wrapped: r > first_abs,
                cells,
            });
        }

        let logical = links::logical_line(&grid_rows, 0)?;
        links::link_at(
            &logical,
            cols,
            col,
            abs_row,
            self.object_links,
            self.suffix_source.as_ref(),
        )
    }

    /// Encode a physical key event via `ghostty_vt::KeyEncoder` synced to current terminal modes.
    pub fn handle_key_event(
        &mut self,
        action: KeyAction,
        key: Key,
        mods: Mods,
        text: Option<&str>,
        unshifted_codepoint: Option<u32>,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        self.key_encoder.set_from_terminal(&self.terminal)?;
        let mut ev = KeyEvent::new()?;
        ev.action(action).key(key).mods(mods);
        if let Some(cp) = unshifted_codepoint {
            ev.unshifted_codepoint(cp);
        }
        if let Some(t) = text {
            ev.text(t);
        }
        let encoded = self.key_encoder.encode(&ev)?;
        if !encoded.is_empty() {
            self.push_event(TerminalEngineEvent::Input {
                bytes: encoded,
                user_input: true,
            });
        }
        Ok(self.drain_events())
    }

    /// Translate macOS editing keys (`U2242` and `U399` Shift+Enter) into input events.
    pub fn handle_mac_key(&mut self, event: MacKeyEvent) -> Vec<TerminalEngineEvent> {
        if let Some(bytes) = mac_keys::key_bytes(event) {
            self.push_event(TerminalEngineEvent::Input {
                bytes: bytes.as_bytes().to_vec(),
                user_input: true,
            });
        }
        self.drain_events()
    }

    /// Handle a mouse event in surface-local physical pixels (after padding subtraction).
    ///
    /// When mouse tracking is enabled, encodes via `ghostty_vt::MouseEncoder`.
    /// Otherwise, left clicks hit-test links and emit `TerminalEngineEvent::Link`.
    pub fn handle_mouse_event(
        &mut self,
        action: MouseAction,
        button: Option<MouseButton>,
        mods: Mods,
        x_px: f32,
        y_px: f32,
    ) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        let tracking = self.terminal.mouse_tracking().unwrap_or(false);
        if tracking {
            self.mouse_encoder.set_from_terminal(&self.terminal)?;
            self.mouse_encoder.size(
                self.surface_width_px,
                self.surface_height_px,
                self.cell_width_px,
                self.cell_height_px,
            )?;
            let mut ev = MouseEvent::new()?;
            ev.action(action).mods(mods).position(x_px, y_px);
            if let Some(btn) = button {
                ev.button(btn);
            } else {
                ev.no_button();
            }
            let encoded = self.mouse_encoder.encode(&ev)?;
            if !encoded.is_empty() {
                self.push_event(TerminalEngineEvent::Input {
                    bytes: encoded,
                    user_input: true,
                });
            }
            return Ok(self.drain_events());
        }

        if action == MouseAction::Press && button == Some(MouseButton::Left) && x_px >= 0.0 && y_px >= 0.0 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let col = (x_px / (self.cell_width_px.max(1) as f32)).floor() as usize;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let row = (y_px / (self.cell_height_px.max(1) as f32)).floor() as usize;
            if let Some(printed) = self.link_at(col, row) {
                self.push_event(TerminalEngineEvent::Link(printed));
            }
        }

        Ok(self.drain_events())
    }

    /// Paste text into the terminal respecting bracketed paste / Kitty paste modes.
    pub fn paste(&mut self, text: &str) -> Result<Vec<TerminalEngineEvent>, EngineError> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.in_paste = true;
        }
        let mut paste = Paste::text(text.as_bytes().to_vec());
        paste.source = PasteSource::Clipboard;
        paste.allow_unsafe = true;
        let res = self.terminal.paste(&paste);
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.in_paste = false;
        }
        let _ = res?;
        self.drain_effects();
        Ok(self.drain_events())
    }

    fn read_grid_row_cells(&self, abs_row: usize) -> Vec<GridCell> {
        let cols = self.cols();
        let Ok(y) = u32::try_from(abs_row) else {
            return Vec::new();
        };
        let mut cells = Vec::with_capacity(cols);
        for col in 0..cols {
            let Ok(x) = u16::try_from(col) else {
                break;
            };
            let Ok(cell) = self
                .terminal
                .cell_at(PointTag::Screen, PointCoord { x, y })
            else {
                cells.push(GridCell { ch: ' ', width: 1 });
                continue;
            };
            match cell.wide {
                Wide::SpacerTail | Wide::SpacerHead => {
                    cells.push(GridCell { ch: ' ', width: 0 });
                }
                Wide::Wide => {
                    let ch = char::from_u32(cell.codepoint).unwrap_or(' ');
                    cells.push(GridCell { ch, width: 2 });
                }
                Wide::Narrow => {
                    let ch = if cell.has_text {
                        char::from_u32(cell.codepoint).unwrap_or(' ')
                    } else {
                        ' '
                    };
                    cells.push(GridCell { ch, width: 1 });
                }
            }
        }
        cells
    }

    fn push_event(&mut self, event: TerminalEngineEvent) {
        if let Some(host_event) = event.to_host_event()
            && let Some(sink) = self.event_sink.as_mut()
        {
            sink(host_event);
        }
        self.pending_events.push(event);
    }

    fn drain_effects(&mut self) {
        let (replies, titles, pwds, prompts, statuses, unknowns, clip_writes) = {
            let Ok(mut guard) = self.effects_bus.lock() else {
                return;
            };
            (
                std::mem::take(&mut guard.pty_replies),
                std::mem::take(&mut guard.titles),
                std::mem::take(&mut guard.pwds),
                std::mem::take(&mut guard.semantic_prompts),
                std::mem::take(&mut guard.program_statuses),
                std::mem::take(&mut guard.unknown_sequences),
                std::mem::take(&mut guard.clipboard_writes),
            )
        };

        for (bytes, is_paste) in replies {
            if is_paste {
                self.push_event(TerminalEngineEvent::Input {
                    bytes,
                    user_input: true,
                });
            } else if should_forward_pty_reply(&bytes) {
                self.push_event(TerminalEngineEvent::Input {
                    bytes,
                    user_input: false,
                });
            }
        }

        for title in titles {
            self.last_title = title.clone();
            self.push_event(TerminalEngineEvent::Title(title));
        }

        for raw_pwd in pwds {
            self.turns.osc7(&raw_pwd);
            let decoded = gpu_terminal_host::turns::directory_of(&raw_pwd)
                .unwrap_or_else(|| raw_pwd.clone());
            self.last_pwd = decoded.clone();
            self.push_event(TerminalEngineEvent::Pwd(decoded));
        }

        for prompt in prompts {
            self.apply_semantic_prompt(prompt);
        }

        for status in statuses {
            let ev = ProgramStatusEvent::from(status);
            self.last_status = Some(ev.clone());
            self.push_event(TerminalEngineEvent::ProgramStatus(ev));
        }

        for unknown in unknowns {
            self.apply_unknown_sequence(unknown);
        }

        for clip in clip_writes {
            self.last_clipboard_write = Some(clip.clone());
            self.push_event(TerminalEngineEvent::ClipboardWrite(clip));
        }
    }

    fn apply_semantic_prompt(&mut self, event: SemanticPromptEvent) {
        let data = match event.kind {
            SemanticPromptKind::PromptStart => {
                if event.prompt_kind != ghostty_vt::PromptKind::Primary {
                    return;
                }
                "A".to_owned()
            }
            SemanticPromptKind::InputStart => "B".to_owned(),
            SemanticPromptKind::OutputStart => "C".to_owned(),
            SemanticPromptKind::CommandEnd => match event.exit_code {
                Some(code) => format!("D;{code}"),
                None => "D".to_owned(),
            },
        };
        let screen_view = TerminalScreenView {
            terminal: &self.terminal,
        };
        self.turns.osc133(&data, &screen_view);
    }

    fn apply_unknown_sequence(&mut self, seq: UnknownSequence) {
        if seq.kind != UnknownKind::Osc {
            return;
        }
        let text = String::from_utf8_lossy(&seq.content);
        if let Some(body) = text.strip_prefix("7503;") {
            self.apply_osc_7503(body);
        } else if let Some(body) = text.strip_prefix("7501;")
            && let Some(status) = parse_osc_7501_fallback(body)
        {
            self.last_status = Some(status.clone());
            self.push_event(TerminalEngineEvent::ProgramStatus(status));
        }
    }

    fn apply_osc_7503(&mut self, body: &str) {
        let parts: Vec<&str> = body.split(';').collect();
        let Some(first) = parts.first().copied() else {
            return;
        };
        let rest = parts.get(1..).unwrap_or(&[]);
        let (cursor_row, cursor_col) = self.cursor();
        let cols = self.cols();

        match first {
            "picture" => {
                let (_direct, advance) = self.pictures.place(rest, cursor_row, cursor_col, cols);
                if let Some(adv) = advance {
                    self.advance_cursor_for_picture(adv.down_rows, adv.to_col);
                }
            }
            "delete" => {
                self.pictures.delete(rest);
            }
            _ => {
                // Support shorthand `OSC 7503;id=1;cols=12;rows=4;alt=...` form used by verification fixtures.
                let normalized = normalize_shorthand_osc_7503(&parts);
                let refs: Vec<&str> = normalized.iter().map(String::as_str).collect();
                let (_direct, advance) = self.pictures.place(&refs, cursor_row, cursor_col, cols);
                if let Some(adv) = advance {
                    self.advance_cursor_for_picture(adv.down_rows, adv.to_col);
                }
            }
        }
    }

    fn advance_cursor_for_picture(&mut self, down_rows: usize, to_col: usize) {
        let mut seq = String::new();
        for _ in 0..down_rows {
            seq.push('\n');
        }
        let col_1based = to_col.saturating_add(1);
        seq.push_str(&format!("\x1b[{col_1based}G"));
        self.terminal.vt_write(seq.as_bytes());
    }
}

/// Lightweight read-only `Screen` view over `&Terminal` so `Turns` can inspect screen rows
/// without borrowing all of `GhosttyBackend`.
struct TerminalScreenView<'a> {
    terminal: &'a Terminal,
}

impl Screen for TerminalScreenView<'_> {
    fn line_trimmed(&self, row: usize) -> Option<String> {
        self.line_full(row).map(|s| s.trim_end().to_owned())
    }

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
        let total = self.terminal.total_rows().unwrap_or(0);
        if row >= total {
            return None;
        }
        let cols = self.cols();
        let y = u32::try_from(row).ok()?;
        let start = from_col.min(cols);
        let end = to_col.unwrap_or(cols).min(cols);
        if start >= end {
            return Some(String::new());
        }
        let mut out = String::with_capacity(end.saturating_sub(start));
        for col in start..end {
            let Ok(x) = u16::try_from(col) else {
                break;
            };
            let Ok(cell) = self
                .terminal
                .cell_at(PointTag::Screen, PointCoord { x, y })
            else {
                out.push(' ');
                continue;
            };
            if matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
                continue;
            }
            if cell.has_text {
                if let Ok(cluster) = self
                    .terminal
                    .cell_graphemes_at(PointTag::Screen, PointCoord { x, y })
                    && !cluster.is_empty()
                {
                    out.push_str(&cluster);
                    continue;
                }
                if let Some(ch) = char::from_u32(cell.codepoint) {
                    out.push(ch);
                } else {
                    out.push(' ');
                }
            } else {
                out.push(' ');
            }
        }
        Some(out.trim_end().to_owned())
    }

    fn line_full(&self, row: usize) -> Option<String> {
        let total = self.terminal.total_rows().unwrap_or(0);
        if row >= total {
            return None;
        }
        let cols = self.cols();
        let y = u32::try_from(row).ok()?;
        let mut out = String::with_capacity(cols);
        for col in 0..cols {
            let Ok(x) = u16::try_from(col) else {
                break;
            };
            let Ok(cell) = self
                .terminal
                .cell_at(PointTag::Screen, PointCoord { x, y })
            else {
                out.push(' ');
                continue;
            };
            if matches!(cell.wide, Wide::SpacerTail | Wide::SpacerHead) {
                continue;
            }
            if cell.has_text {
                if let Ok(cluster) = self
                    .terminal
                    .cell_graphemes_at(PointTag::Screen, PointCoord { x, y })
                    && !cluster.is_empty()
                {
                    out.push_str(&cluster);
                    continue;
                }
                if let Some(ch) = char::from_u32(cell.codepoint) {
                    out.push(ch);
                } else {
                    out.push(' ');
                }
            } else {
                out.push(' ');
            }
        }
        Some(out)
    }

    fn is_wrapped(&self, row: usize) -> bool {
        let Ok(y) = u32::try_from(row) else {
            return false;
        };
        self.terminal
            .row_wrapped_continuation(PointTag::Screen, y)
            .unwrap_or(false)
    }

    fn cursor(&self) -> (usize, usize) {
        let base = self.base_y();
        let cur = self.terminal.cursor().unwrap_or(CursorPos {
            x: 0,
            y: 0,
            pending_wrap: false,
            visible: true,
            at_prompt: false,
        });
        (
            base.saturating_add(usize::from(cur.y)),
            usize::from(cur.x),
        )
    }

    fn cols(&self) -> usize {
        usize::from(self.terminal.cols().unwrap_or(80))
    }

    fn rows(&self) -> usize {
        usize::from(self.terminal.rows().unwrap_or(24))
    }

    fn base_y(&self) -> usize {
        self.terminal.scrollback_rows().unwrap_or(0)
    }

    fn viewport_y(&self) -> usize {
        self.terminal
            .scrollbar()
            .ok()
            .and_then(|sb| usize::try_from(sb.offset).ok())
            .unwrap_or(0)
    }
}

impl Screen for GhosttyBackend {
    fn line_trimmed(&self, row: usize) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_trimmed(row)
    }

    fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_slice(row, from_col, to_col)
    }

    fn line_full(&self, row: usize) -> Option<String> {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .line_full(row)
    }

    fn is_wrapped(&self, row: usize) -> bool {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .is_wrapped(row)
    }

    fn cursor(&self) -> (usize, usize) {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .cursor()
    }

    fn cols(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .cols()
    }

    fn rows(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .rows()
    }

    fn base_y(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .base_y()
    }

    fn viewport_y(&self) -> usize {
        TerminalScreenView {
            terminal: &self.terminal,
        }
        .viewport_y()
    }
}

impl TerminalBackend for GhosttyBackend {
    fn write(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let might_have_osc = self.in_osc
            || (self.pending_esc && bytes.first() == Some(&b']'))
            || contains_osc_introducer(bytes);

        if !might_have_osc {
            self.terminal.vt_write(bytes);
            self.pending_esc = bytes.last() == Some(&0x1b);
            self.drain_effects();
            return;
        }

        // Pause at every OSC terminator so OSC 133 turns and OSC 7503 pictures observe the
        // exact live cursor position and screen text at that point in the VT stream.
        let mut offset = 0usize;
        while offset < bytes.len() {
            let Some(rest) = bytes.get(offset..) else {
                break;
            };
            match self.terminal.vt_write_until_osc_end(rest) {
                Ok((consumed, stopped_at_osc)) => {
                    if consumed == 0 {
                        self.terminal.vt_write(rest);
                        self.drain_effects();
                        break;
                    }
                    let slice = rest.get(..consumed).unwrap_or(&[]);
                    if stopped_at_osc {
                        self.in_osc = false;
                    } else if contains_osc_introducer(slice)
                        || (self.pending_esc && slice.first() == Some(&b']'))
                    {
                        self.in_osc = true;
                    }
                    self.pending_esc = slice.last() == Some(&0x1b);
                    offset = offset.saturating_add(consumed);
                    let status_before = self.pending_events.len();
                    self.drain_effects();
                    if stopped_at_osc
                        && !self
                            .pending_events
                            .get(status_before..)
                            .unwrap_or(&[])
                            .iter()
                            .any(|e| matches!(e, TerminalEngineEvent::ProgramStatus(_)))
                        && let Some(status) = extract_fallback_osc_7501(slice)
                    {
                        self.last_status = Some(status.clone());
                        self.push_event(TerminalEngineEvent::ProgramStatus(status));
                    }
                    // Check if any OSC remains in the tail; if not, flush tail at full SIMD speed.
                    if let Some(tail) = bytes.get(offset..)
                        && !tail.is_empty()
                        && !self.in_osc
                        && !(self.pending_esc && tail.first() == Some(&b']'))
                        && !contains_osc_introducer(tail)
                    {
                        self.terminal.vt_write(tail);
                        self.pending_esc = tail.last() == Some(&0x1b);
                        self.drain_effects();
                        break;
                    }
                }
                Err(_) => {
                    self.terminal.vt_write(rest);
                    self.pending_esc = rest.last() == Some(&0x1b);
                    self.drain_effects();
                    break;
                }
            }
        }
    }

    fn resize(&mut self, size: Size) {
        let _ = self.resize_grid(size.cols, size.rows);
    }

    fn set_theme(&mut self, theme: ThemePalette) {
        self.theme = theme;
        apply_terminal_theme(&mut self.terminal, &theme);
        if let Ok(mut guard) = self.effects_bus.lock() {
            guard.color_scheme = color_scheme_for_bg(theme.bg);
        }
    }

    fn set_font(&mut self, family: String, size: f32, line_height: f32) {
        self.font.family = family;
        self.font.size_pt = size;
        self.font.line_height = line_height;
    }

    fn set_focus(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if self.terminal.mode(Mode::FocusEvent).unwrap_or(false) {
            let seq = if focused { b"\x1b[I" } else { b"\x1b[O" };
            self.push_event(TerminalEngineEvent::Input {
                bytes: seq.to_vec(),
                user_input: false,
            });
        }
        self.push_event(TerminalEngineEvent::Focus(focused));
    }

    fn scroll(&mut self, delta_lines: i32) {
        let delta = isize::try_from(delta_lines).unwrap_or(0);
        let _ = self.terminal.scroll_viewport(ScrollViewport::Delta(delta));
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
    }

    fn scroll_to_bottom(&mut self) {
        let _ = self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
    }

    fn find(&mut self, query: &str, backwards: bool) -> bool {
        if query.is_empty() {
            let _ = self.terminal.set_selection(None);
            self.search_cursor = None;
            return false;
        }

        let Ok(mut search) = Search::new(&mut self.terminal) else {
            return false;
        };
        if search.set_needle(Some(query.as_bytes())).is_err() || search.run().is_err() {
            return false;
        }
        let total = search.total_matches().unwrap_or(0);
        if total == 0 {
            drop(search);
            let _ = self.terminal.set_selection(None);
            self.search_cursor = None;
            return false;
        }

        let target = match &self.search_cursor {
            Some(cursor) if cursor.query == query => {
                if backwards {
                    cursor.index.saturating_add(1) % total
                } else if cursor.index == 0 {
                    total.saturating_sub(1)
                } else {
                    cursor.index.saturating_sub(1)
                }
            }
            _ => {
                if backwards {
                    0
                } else {
                    total.saturating_sub(1)
                }
            }
        };

        let mut selected = None;
        for _ in 0..=target {
            if let Ok(sel) = search.select_next() {
                selected = sel;
            }
        }
        drop(search);

        if let Some(sel) = selected {
            let _ = self.terminal.set_selection(Some(&sel));
            self.search_cursor = Some(SearchCursor {
                query: query.to_owned(),
                index: target,
            });
            true
        } else {
            false
        }
    }

    fn selection(&self) -> String {
        let Ok(Some(sel)) = self.terminal.selection() else {
            return String::new();
        };
        let Ok(mut fmt) = Formatter::new(&self.terminal) else {
            return String::new();
        };
        if fmt.set_format(Format::Plain).is_err()
            || fmt.set_selection(Some(&sel)).is_err()
            || fmt.set_trim(true).is_err()
        {
            return String::new();
        }
        fmt.format()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
    }

    fn serialize(&self) -> SerializedScreen {
        let cols = self.terminal.cols().unwrap_or(80);
        let rows = self.terminal.rows().unwrap_or(24);
        let data = Formatter::new(&self.terminal)
            .and_then(|mut fmt| {
                fmt.set_format(Format::Vt)?;
                fmt.set_extras(
                    EXTRA_STYLE | EXTRA_HYPERLINK | EXTRA_CURSOR | EXTRA_PWD | EXTRA_MODES,
                )?;
                fmt.format()
            })
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        SerializedScreen { cols, rows, data }
    }

    fn screen(&self) -> &dyn Screen {
        self
    }

    fn set_event_sink(&mut self, sink: Box<dyn FnMut(TerminalEvent) + Send>) {
        self.event_sink = Some(sink);
    }
}

fn build_effects(bus: Arc<Mutex<EffectsBuffer>>) -> Effects {
    let pty_bus = Arc::clone(&bus);
    let title_bus = Arc::clone(&bus);
    let pwd_bus = Arc::clone(&bus);
    let prompt_bus = Arc::clone(&bus);
    let status_bus = Arc::clone(&bus);
    let unknown_bus = Arc::clone(&bus);
    let clip_write_bus = Arc::clone(&bus);
    let clip_read_bus = Arc::clone(&bus);
    let scheme_bus = bus;

    Effects {
        write_pty: Some(Box::new(move |data| {
            if let Ok(mut guard) = pty_bus.lock() {
                let in_paste = guard.in_paste;
                guard.pty_replies.push((data.to_vec(), in_paste));
            }
        })),
        title_changed: Some(Box::new(move |title| {
            if let Ok(mut guard) = title_bus.lock() {
                guard.titles.push(title.to_owned());
            }
        })),
        pwd_changed: Some(Box::new(move |pwd| {
            if let Ok(mut guard) = pwd_bus.lock() {
                guard.pwds.push(pwd.to_owned());
            }
        })),
        semantic_prompt: Some(Box::new(move |ev| {
            if let Ok(mut guard) = prompt_bus.lock() {
                guard.semantic_prompts.push(ev);
            }
        })),
        program_status: Some(Box::new(move |status| {
            if let Ok(mut guard) = status_bus.lock() {
                guard.program_statuses.push(status);
            }
        })),
        unknown_sequence: Some(Box::new(move |seq| {
            if let Ok(mut guard) = unknown_bus.lock() {
                guard.unknown_sequences.push(seq);
            }
        })),
        clipboard_write: Some(Box::new(move |req| {
            let location = match req.location() {
                ClipboardLocation::Standard => "standard",
                ClipboardLocation::Selection => "selection",
                ClipboardLocation::Primary => "primary",
            };
            let (mime, data) = req
                .contents()
                .into_iter()
                .next()
                .unwrap_or_else(|| ("text/plain".to_owned(), Vec::new()));
            if let Ok(mut guard) = clip_write_bus.lock() {
                guard.clipboard_writes.push(ClipboardWriteEvent {
                    location: location.to_owned(),
                    mime,
                    data,
                });
            }
            (ClipboardWriteResult::Success, false)
        })),
        clipboard_read: Some(Box::new(move |req| {
            let provider = clip_read_bus
                .lock()
                .ok()
                .and_then(|g| g.clipboard_read_provider.clone());
            let mimes = req.mimes();
            provider.and_then(|f| f(&mimes))
        })),
        color_scheme: Some(Box::new(move || {
            scheme_bus.lock().ok().map(|g| g.color_scheme)
        })),
    }
}

fn contains_osc_introducer(bytes: &[u8]) -> bool {
    let mut prev_esc = false;
    for &b in bytes {
        if b == 0x9d || (prev_esc && b == b']') {
            return true;
        }
        prev_esc = b == 0x1b;
    }
    false
}

/// Filter `libghostty-vt` `write_pty` replies through `gpu_terminal_host::daemon_replies`
/// so roundup never double-replies to DA1, XTVERSION, or OSC 10/11 queries.
fn should_forward_pty_reply(bytes: &[u8]) -> bool {
    let Some(query) = classify_pty_reply(bytes) else {
        return true;
    };
    daemon_replies::decide(&query) == Reply::Forward
}

fn classify_pty_reply(bytes: &[u8]) -> Option<TerminalQuery> {
    // DA1 reply: `ESC [ ? <params> c`
    if bytes.starts_with(b"\x1b[?") && bytes.last() == Some(&b'c') {
        return Some(TerminalQuery::Csi {
            prefix: None,
            params: String::new(),
            final_byte: 'c',
        });
    }
    // XTVERSION reply: `ESC P > | ... ST`
    if bytes.starts_with(b"\x1bP>|") {
        return Some(TerminalQuery::Csi {
            prefix: Some('>'),
            params: "0".to_owned(),
            final_byte: 'q',
        });
    }
    // OSC 10 foreground color query reply: `ESC ] 10 ; ...`
    if bytes.starts_with(b"\x1b]10;") {
        return Some(TerminalQuery::Osc {
            code: 10,
            data: "?".to_owned(),
        });
    }
    // OSC 11 background color query reply: `ESC ] 11 ; ...`
    if bytes.starts_with(b"\x1b]11;") {
        return Some(TerminalQuery::Osc {
            code: 11,
            data: "?".to_owned(),
        });
    }
    None
}

fn color_scheme_for_bg(bg: Rgba) -> ColorScheme {
    let lum = 0.2126 * f32::from(bg.r) + 0.7152 * f32::from(bg.g) + 0.0722 * f32::from(bg.b);
    if lum > 128.0 {
        ColorScheme::Light
    } else {
        ColorScheme::Dark
    }
}

fn apply_terminal_theme(terminal: &mut Terminal, theme: &ThemePalette) {
    let mut ansi = [Rgb::new(0, 0, 0); 16];
    for (dst, src) in ansi.iter_mut().zip(theme.ansi.iter()) {
        *dst = Rgb::new(src.r, src.g, src.b);
    }
    let _ = terminal.set_default_colors(
        Rgb::new(theme.fg.r, theme.fg.g, theme.fg.b),
        Rgb::new(theme.bg.r, theme.bg.g, theme.bg.b),
        Rgb::new(theme.cursor.r, theme.cursor.g, theme.cursor.b),
        &ansi,
    );
}

fn normalize_shorthand_osc_7503(parts: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(parts.len().saturating_add(1));
    let mut has_path = false;
    let mut has_action = false;
    let mut alt_val: Option<&str> = None;

    for &part in parts {
        let Some((key, val)) = part.split_once('=') else {
            continue;
        };
        match key {
            "id" => out.push(format!("i={val}")),
            "cols" => out.push(format!("c={val}")),
            "rows" => out.push(format!("r={val}")),
            "path" => {
                has_path = true;
                out.push(format!("path={val}"));
            }
            "alt" => {
                alt_val = Some(val);
            }
            "a" => {
                has_action = true;
                out.push(format!("a={val}"));
            }
            _ => out.push(part.to_owned()),
        }
    }
    if !has_path && let Some(alt) = alt_val {
        out.push(format!("path={alt}"));
    }
    if !has_action {
        out.push("U=1".to_owned());
    }
    out
}

fn extract_fallback_osc_7501(slice: &[u8]) -> Option<ProgramStatusEvent> {
    // Locate the trailing `ESC ] 7501;` (or 8-bit `0x9d 7501;`) in `slice`.
    let marker = b"7501;";
    let pos = slice
        .windows(marker.len())
        .rposition(|w| w == marker)?;
    let has_osc_intro = (pos >= 2 && slice.get(pos - 2..pos) == Some(b"\x1b]"))
        || (pos >= 1 && slice.get(pos - 1) == Some(&0x9d));
    if !has_osc_intro {
        return None;
    }
    let body_bytes = slice.get(pos + marker.len()..)?;
    let trimmed = if body_bytes.ends_with(b"\x1b\\") {
        body_bytes.get(..body_bytes.len().saturating_sub(2))?
    } else if body_bytes.ends_with(b"\x07") || body_bytes.ends_with(&[0x9c]) {
        body_bytes.get(..body_bytes.len().saturating_sub(1))?
    } else {
        body_bytes
    };
    parse_osc_7501_fallback(&String::from_utf8_lossy(trimmed))
}

fn parse_osc_7501_fallback(body: &str) -> Option<ProgramStatusEvent> {
    let mut state = String::new();
    let mut kind = "none".to_owned();
    let mut progress = None;
    let mut id = String::new();
    let mut app = String::new();
    let mut title = String::new();
    let mut message = String::new();

    for token in body.split([';', ':']) {
        let Some((k, v)) = token.split_once('=') else {
            continue;
        };
        match k {
            "state" => state = v.to_owned(),
            "kind" => kind = v.to_owned(),
            "progress" => progress = v.parse::<u8>().ok(),
            "id" => id = v.to_owned(),
            "app" => app = v.to_owned(),
            "title" | "label" => title = decode_percent_basic(v),
            "msg" | "message" => message = decode_percent_basic(v),
            _ => {}
        }
    }
    if state.is_empty() {
        return None;
    }
    Some(ProgramStatusEvent {
        state,
        kind,
        progress,
        id,
        app,
        title,
        message,
    })
}

fn decode_percent_basic(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes.get(i) == Some(&b'%')
            && let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2))
            && let (Some(h), Some(l)) = (hex_nibble(hi), hex_nibble(lo))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        if let Some(&b) = bytes.get(i) {
            out.push(b);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
