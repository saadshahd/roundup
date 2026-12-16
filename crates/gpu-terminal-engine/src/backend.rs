//! `GhosttyBackend`: fuses `ghostty_vt::Terminal` with `gpu_terminal_host` protocol state.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use ghostty_vt::{
    EXTRA_CURSOR, EXTRA_HYPERLINK, EXTRA_MODES, EXTRA_PWD, EXTRA_STYLE, Format, Formatter, Key,
    KeyAction, KeyEncoder, KeyEvent, Mode, Mods, MouseAction, MouseButton, MouseEncoder,
    MouseEvent, Paste, PasteSource, PointCoord, PointTag, ScrollViewport, Search,
    SemanticPromptEvent, Terminal, UnknownKind, UnknownSequence, Wide,
};
use gpu_renderer::FontConfig;
use gpu_terminal_host::contract::{
    PlayLineMatch, PrintedLink, Screen, ScrollPlace, ScrollRange, SerializedScreen, Size,
    TerminalBackend, TerminalEvent, ThemePalette,
};
use gpu_terminal_host::links::{self, BundledSuffixes, GridCell, GridRow, SuffixSource};
use gpu_terminal_host::mac_keys::{self, KeyEvent as MacKeyEvent};
use gpu_terminal_host::pictures::Pictures;
use gpu_terminal_host::play_lines;
use gpu_terminal_host::scroll_anchor;
use gpu_terminal_host::turns::SelectRange;

use crate::EngineError;
use crate::effects::{ClipboardReadProvider, EffectsBuffer, build_effects};
use crate::events::{ClipboardWriteEvent, ProgramStatusEvent, TerminalEngineEvent};
use crate::frame_bridge::default_theme_palette;
use crate::osc::{
    contains_osc_introducer, extract_fallback_osc_7501, normalize_shorthand_osc_7503,
    parse_osc_7501_fallback, should_forward_pty_reply,
};
use crate::screen_view::TerminalScreenView;
use crate::theme::{apply_terminal_theme, color_scheme_for_bg};
use crate::turns_ux::SemanticTurnTracker;
use crate::turns_ux::projection::resolve_visual_viewport_top;

mod turns;
mod selection;

const UNKNOWN_SEQ_MAX_BYTES: usize = 64 * 1024;
const DEFAULT_SCROLLBACK_LINES: usize = 10_000;
/// Cap scrollback byte budget alongside `DEFAULT_SCROLLBACK_LINES` so libghostty-vt's
/// 10 KiB default does not evict turns after ~500 rows while keeping 10x RSS well below 100 MiB.
const DEFAULT_SCROLLBACK_MAX_BYTES: usize = 8 * 1024 * 1024;

struct SearchCursor {
    query: String,
    index: usize,
}

/// Safe Rust VT + protocol backend backed by `ghostty_vt::Terminal` and `gpu_terminal_host`.
pub struct GhosttyBackend {
    terminal: Terminal,
    effects_bus: Arc<Mutex<EffectsBuffer>>,
    turns: SemanticTurnTracker,
    folded_scroll_offset: Option<usize>,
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
    last_grid: Option<(usize, usize, u32, u32)>,
    last_title: String,
    last_pwd: String,
    last_status: Option<ProgramStatusEvent>,
    last_clipboard_write: Option<ClipboardWriteEvent>,
    search_cursor: Option<SearchCursor>,
    selected_turn_range: Option<SelectRange>,
    /// Viewport cell a left-button drag started on, while the button is down.
    select_anchor: Option<PointCoord>,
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
        // libghostty-vt caps scrollback by bytes too (10 KiB default), which prunes
        // deep history long before the line limit; 8 MiB keeps 10x RSS under 100 MiB.
        if scrollback_lines.is_none_or(|lines| lines > 0) {
            terminal.set_scrollback_bytes(DEFAULT_SCROLLBACK_MAX_BYTES)?;
        }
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
            turns: SemanticTurnTracker::new(),
            folded_scroll_offset: None,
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
            last_grid: None,
            last_title: String::new(),
            last_pwd: String::new(),
            last_status: None,
            last_clipboard_write: None,
            search_cursor: None,
            selected_turn_range: None,
            select_anchor: None,
            pending_events: Vec::new(),
            event_sink: None,
            suffix_source: Box::new(BundledSuffixes),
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

    /// Borrow a lightweight read-only `Screen` view over the terminal.
    pub(crate) fn screen_view(&self) -> TerminalScreenView<'_> {
        TerminalScreenView::new(&self.terminal)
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

    /// Replace the snapshot-restored OSC 7503 picture table (`U5984d`).
    pub fn set_pictures(&mut self, pictures: Option<&BTreeMap<String, String>>) {
        self.pictures.set_pictures(pictures);
    }

    /// Full terminal reset (`RIS` + clear turns, pictures, selection, search cursor, scrollback view).
    pub fn reset(&mut self) {
        let _ = self.terminal.set_selection(None);
        self.terminal.vt_write(b"\x1bc");
        let _ = self.terminal.scroll_viewport(ScrollViewport::Bottom);
        self.turns = SemanticTurnTracker::new();
        self.folded_scroll_offset = None;
        self.pictures = Pictures::new();
        self.search_cursor = None;
        self.selected_turn_range = None;
        self.select_anchor = None;
        self.in_osc = false;
        self.pending_esc = false;
        self.drain_effects();
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
    }

    /// Whether the viewport currently sits at the newest line (`viewport_y >= base_y`).
    #[must_use]
    pub fn is_at_bottom(&self) -> bool {
        self.viewport_y() >= self.base_y()
    }

    /// Whether the running program has enabled any mouse tracking mode (`DECSET 1000/1002/1003`).
    #[must_use]
    pub fn is_mouse_tracking(&self) -> bool {
        self.terminal.mouse_tracking().unwrap_or(false)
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
    /// A no-op when the grid and cell pixels are unchanged, so geometry syncs that arrive
    /// per animation frame during a resize do not reflow the screen (no wave re-render).
    pub fn resize_grid(&mut self, cols: u16, rows: u16) -> Result<(), EngineError> {
        let c = cols.max(2);
        let r = rows.max(1);
        if let (Ok(c0), Ok(r0)) = (self.terminal.cols(), self.terminal.rows())
            && c0 == c
            && r0 == r
            && self.last_grid
                == Some((
                    usize::from(c0),
                    usize::from(r0),
                    self.cell_width_px,
                    self.cell_height_px,
                ))
        {
            return Ok(());
        }
        self.terminal
            .resize(c, r, self.cell_width_px, self.cell_height_px)?;
        self.last_grid = Some((usize::from(c), usize::from(r), self.cell_width_px, self.cell_height_px));
        self.turns.prune_evicted();
        self.clamp_folded_scroll();
        Ok(())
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
        let target =
            scroll_anchor::resolve_scroll_line(self.base_y(), place, |row| self.line_trimmed(row));
        let _ = self.terminal.scroll_viewport(ScrollViewport::Row(target));
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
        self.drain_events()
    }

    /// Current virtual scrollbar range in rows.
    #[must_use]
    pub fn scroll_range(&self) -> ScrollRange {
        if self.turns.has_folded_turns() {
            let visible_rows = self.rows();
            let total_rows = self
                .turns
                .visual_projection(&self.terminal)
                .total_visual_rows()
                .max(visible_rows);
            return ScrollRange {
                visible_rows,
                total_rows,
            };
        }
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

        let mut grid_rows =
            Vec::with_capacity(last_abs.saturating_sub(first_abs).saturating_add(1));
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

    /// Queue raw bytes as user input (the Meta prefix of an Option chord, which
    /// `KeyEncoder` cannot produce: it drops printable Alt keys without text).
    pub fn send_user_input(&mut self, bytes: Vec<u8>) -> Vec<TerminalEngineEvent> {
        if !bytes.is_empty() {
            self.push_event(TerminalEngineEvent::Input {
                bytes,
                user_input: true,
            });
        }
        self.drain_events()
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

        if action == MouseAction::Press
            && button == Some(MouseButton::Left)
            && x_px >= 0.0
            && y_px >= 0.0
        {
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
            let Ok(cell) = self.terminal.cell_at(PointTag::Screen, PointCoord { x, y }) else {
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
            self.turns.record_osc7(&raw_pwd);
            let decoded =
                gpu_terminal_host::turns::directory_of(&raw_pwd).unwrap_or_else(|| raw_pwd.clone());
            self.last_pwd = decoded.clone();
            self.push_event(TerminalEngineEvent::Pwd(decoded));
        }

        for prompt in prompts {
            self.apply_semantic_prompt(prompt);
        }

        for status in statuses {
            let ev = ProgramStatusEvent::from(status);
            self.turns.record_program_status(&ev);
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
        self.turns.apply_semantic_prompt(&self.terminal, &event);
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
            self.turns.record_program_status(&status);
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
                        self.turns.record_program_status(&status);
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
        if self.turns.has_folded_turns() {
            let projection = self.turns.visual_projection(&self.terminal);
            let vp_rows = self.rows();
            let max_vis_top = projection.total_visual_rows().saturating_sub(vp_rows);
            let cur_vis = resolve_visual_viewport_top(
                &projection,
                &self.terminal,
                vp_rows,
                self.folded_scroll_offset,
            );
            let next_vis = if delta < 0 {
                cur_vis.saturating_sub(delta.unsigned_abs())
            } else {
                cur_vis
                    .saturating_add(delta.unsigned_abs())
                    .min(max_vis_top)
            };
            if next_vis >= max_vis_top {
                self.folded_scroll_offset = None;
                let _ = self.terminal.scroll_viewport(ScrollViewport::Bottom);
            } else {
                self.folded_scroll_offset = Some(next_vis);
                let phys_row = projection.vis_to_phys(next_vis);
                let _ = self.terminal.scroll_viewport(ScrollViewport::Row(phys_row));
            }
        } else {
            let _ = self.terminal.scroll_viewport(ScrollViewport::Delta(delta));
        }
        self.push_event(TerminalEngineEvent::Scroll(self.scroll_range()));
    }

    fn scroll_to_bottom(&mut self) {
        self.folded_scroll_offset = None;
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
