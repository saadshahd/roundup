use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use contracts::terminal::Turn;
use ghostty_vt::{
    ClipboardLocation, ClipboardWrite, ClipboardWriteResult, EXTRA_CHARSETS, EXTRA_CURSOR,
    EXTRA_HYPERLINK, EXTRA_KEYBOARD, EXTRA_KITTY_KEYBOARD, EXTRA_MODES, EXTRA_PROTECTION,
    EXTRA_PWD, EXTRA_SCROLLING_REGION, EXTRA_STYLE, Effects, Extras, Format, Formatter, Mode,
    PointCoord, PointTag, Rgb, Screen, Terminal, TrackedGridRef,
};

use super::boundaries::{Boundary, BoundaryScan};
use super::screen::Seen;
use super::view::{Lines, Pictures, Turns, may_join};
use super::{Error, READ_CHUNK, SNAPSHOT_MAX_BYTES, answers, scheme};

const GHOSTTY_SCROLLBACK_LINES: usize = 10_000;
const GHOSTTY_SCROLLBACK_MAX_BYTES: usize = 64 * 1024 * 1024;

const DEFAULT_FG: Rgb = Rgb::new(0xf5, 0xf5, 0xf7);
const DEFAULT_BG: Rgb = Rgb::new(0x1c, 0x1c, 0x1e);
const DEFAULT_ANSI_16: [Rgb; 16] = [
    Rgb::new(0x00, 0x00, 0x00),
    Rgb::new(0xcd, 0x00, 0x00),
    Rgb::new(0x00, 0xcd, 0x00),
    Rgb::new(0xcd, 0xcd, 0x00),
    Rgb::new(0x00, 0x00, 0xee),
    Rgb::new(0xcd, 0x00, 0xcd),
    Rgb::new(0x00, 0xcd, 0xcd),
    Rgb::new(0xe5, 0xe5, 0xe5),
    Rgb::new(0x7f, 0x7f, 0x7f),
    Rgb::new(0xff, 0x00, 0x00),
    Rgb::new(0x00, 0xff, 0x00),
    Rgb::new(0xff, 0xff, 0x00),
    Rgb::new(0x5c, 0x5c, 0xff),
    Rgb::new(0xff, 0x00, 0xff),
    Rgb::new(0x00, 0xff, 0xff),
    Rgb::new(0xff, 0xff, 0xff),
];

const SNAPSHOT_EXTRAS: Extras = EXTRA_MODES
    | EXTRA_SCROLLING_REGION
    | EXTRA_PWD
    | EXTRA_KEYBOARD
    | EXTRA_CURSOR
    | EXTRA_STYLE
    | EXTRA_HYPERLINK
    | EXTRA_PROTECTION
    | EXTRA_KITTY_KEYBOARD
    | EXTRA_CHARSETS;

const SCREEN_BODY_EXTRAS: Extras = EXTRA_SCROLLING_REGION
    | EXTRA_PWD
    | EXTRA_KEYBOARD
    | EXTRA_CURSOR
    | EXTRA_STYLE
    | EXTRA_HYPERLINK
    | EXTRA_PROTECTION
    | EXTRA_KITTY_KEYBOARD
    | EXTRA_CHARSETS;

const PRIMARY_UNDER_ALT_EXTRAS: Extras = EXTRA_SCROLLING_REGION
    | EXTRA_CURSOR
    | EXTRA_STYLE
    | EXTRA_HYPERLINK
    | EXTRA_PROTECTION
    | EXTRA_CHARSETS;

struct SavedPrimary {
    full: Vec<u8>,
    visible: Vec<u8>,
    cols: u16,
    rows: u16,
    scrollback_rows: usize,
}

pub(super) struct GhosttyScreen {
    terminal: Terminal,
    seen: Arc<Mutex<Seen>>,
    seen_dirty: Arc<AtomicBool>,
    rows: u16,
    cols: u16,
    scrollback_rows: usize,
    scheme_notices: bool,
    palette: Option<scheme::Palette>,
    boundaries: BoundaryScan,
    saved_primary: Option<SavedPrimary>,
    history_floor: Option<TrackedGridRef>,
    lines: Lines,
    turns: Turns,
    pictures: Pictures,
    pictured: bool,
    passing: Option<(u16, u16)>,
    joined: bool,
}

impl GhosttyScreen {
    pub(super) fn new(rows: u16, cols: u16, scrollback: usize) -> Result<Self, Error> {
        let mut terminal = new_configured_terminal(cols, rows, scrollback)?;
        let seen = Arc::new(Mutex::new(Seen::default()));
        let seen_dirty = Arc::new(AtomicBool::new(false));
        let turns = Turns::default();
        install_effects(&mut terminal, &seen, &seen_dirty, &turns)?;

        Ok(Self {
            terminal,
            seen,
            seen_dirty,
            rows,
            cols,
            scrollback_rows: scrollback,
            scheme_notices: false,
            palette: None,
            boundaries: BoundaryScan::Ground,
            saved_primary: None,
            history_floor: None,
            lines: Lines::default(),
            turns,
            pictures: Pictures::default(),
            pictured: false,
            passing: None,
            joined: false,
        })
    }

    pub(super) fn size(&self) -> (u16, u16) {
        (self.rows, self.cols)
    }

    pub(super) fn wear(&mut self, palette: Option<scheme::Palette>) -> Result<(), Error> {
        let Some(palette) = palette.filter(|&palette| self.palette != Some(palette)) else {
            return Ok(());
        };
        let rgb = |[r, g, b]: [u8; 3]| Rgb::new(r, g, b);
        self.terminal
            .set_default_colors(
                rgb(palette.foreground),
                rgb(palette.background),
                rgb(palette.cursor),
                &palette.ansi.map(rgb),
            )
            .map_err(vt_err)?;
        self.palette = Some(palette);
        Ok(())
    }

    pub(super) fn feed_seen(&mut self, data: &[u8]) -> Seen {
        self.feed_bytes(data);
        let mut out = if self.seen_dirty.swap(false, Ordering::AcqRel) {
            self.seen
                .lock()
                .map(|mut guard| std::mem::take(&mut *guard))
                .unwrap_or_default()
        } else {
            Seen::default()
        };
        let notices = self
            .terminal
            .mode(Mode::ReportColorScheme)
            .unwrap_or(self.scheme_notices);
        if notices != self.scheme_notices {
            self.scheme_notices = notices;
            out.requests.push(scheme::Request::Notices(notices));
        }
        out
    }

    fn feed_bytes(&mut self, data: &[u8]) {
        self.joined |= may_join(data);
        for part in data.chunks(READ_CHUNK) {
            self.feed_part(part);
            self.lines.settle(&self.terminal);
            self.pictures.settle_part(&self.terminal);
        }
        if self.terminal.active_screen() == Ok(Screen::Primary) {
            self.saved_primary = None;
        }
    }

    fn feed_part(&mut self, data: &[u8]) {
        let mut pos = 0;
        let mut i = 0;
        while i < data.len() {
            if matches!(self.boundaries, BoundaryScan::Ground) {
                match data
                    .get(i..)
                    .and_then(|rest| rest.iter().position(|&b| b == 0x1b))
                {
                    Some(offset) => i += offset,
                    None => break,
                }
            }
            let Some(&byte) = data.get(i) else {
                break;
            };
            if let Some(boundary) = self
                .boundaries
                .step(byte)
                .filter(|reached| !matches!(reached, Boundary::Rows(_)) || self.pictured)
            {
                if let Some(prefix) = data.get(pos..i)
                    && !prefix.is_empty()
                {
                    self.write_marked(prefix);
                }
                self.lines.settle(&self.terminal);
                self.pictured |= matches!(boundary, Boundary::Picture);
                let before = self.pictures.settle(&self.terminal);
                if matches!(boundary, Boundary::AltEnter)
                    && self.terminal.active_screen() == Ok(Screen::Primary)
                {
                    self.saved_primary = self.capture_primary().ok();
                }
                self.write_marked(&[byte]);
                if let (Boundary::Rows(by), Some(before)) = (boundary, before) {
                    self.pictures.moved(&self.terminal, before, by);
                }
                pos = i + 1;
            }
            i += 1;
        }
        if let Some(rest) = data.get(pos..)
            && !rest.is_empty()
        {
            self.write_marked(rest);
        }
    }

    fn write_marked(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            if let Some((cols, rows)) = self.passing.take()
                && let Some(rest) = data.strip_prefix(b"\\")
            {
                self.terminal.vt_write(b"\\");
                self.pass(cols, rows);
                data = rest;
                continue;
            }
            let Ok((written, ended)) = self.terminal.vt_write_until_osc_end(data) else {
                return;
            };
            let (part, rest) = data.split_at(written.min(data.len()));
            let heard = self.pictures.hear(part, ended);
            if !ended {
                return;
            }
            self.turns.settle(&self.terminal);
            self.passing = heard.and_then(|text| self.pictures.take(&self.terminal, &text));
            data = rest;
        }
    }

    fn pass(&mut self, cols: u16, rows: u16) {
        for part in vec![b'\n'; usize::from(rows - 1)].chunks(READ_CHUNK) {
            self.terminal.vt_write(part);
            self.lines.settle(&self.terminal);
        }
        self.terminal.vt_write(format!("\x1b[{cols}C").as_bytes());
    }

    pub(super) fn take_joined(&mut self) -> bool {
        std::mem::take(&mut self.joined)
    }

    pub(super) fn turns(&mut self) -> Vec<Turn> {
        self.turns.read(&self.terminal, self.lines.first())
    }

    pub(super) fn turn_changes(&self) -> u64 {
        self.turns.changes()
    }

    pub(super) fn pictures(&mut self) -> &Pictures {
        self.pictures.settle(&self.terminal);
        &self.pictures
    }

    pub(super) fn picture_files(&self) -> Vec<std::path::PathBuf> {
        self.pictures.files()
    }

    pub(super) fn view_parts(&mut self) -> (&mut Terminal, &Lines) {
        (&mut self.terminal, &self.lines)
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16, keep: usize) {
        if let Err(err) = self.terminal.resize(cols, rows, 0, 0) {
            log::warn!("terminal ghostty resize failed: {err}");
            return;
        }
        self.lines.rewrapped();
        self.turns.rewrapped();
        self.pictures.rewrapped();
        self.rows = rows;
        self.cols = cols;
        self.scrollback_rows = keep;

        if keep == 0 {
            let _ = self.terminal.set_scrollback_bytes(0);
            let _ = self.terminal.set_scrollback_lines(0);
            self.history_floor = None;
        } else {
            let _ = self
                .terminal
                .set_scrollback_bytes(GHOSTTY_SCROLLBACK_MAX_BYTES);
            let _ = self
                .terminal
                .set_scrollback_lines(keep.max(GHOSTTY_SCROLLBACK_LINES));
            if self.terminal.active_screen() == Ok(Screen::Primary) {
                let avail = self.terminal.scrollback_rows().unwrap_or(0);
                let prev_floor = self.floor_row();
                let new_floor = avail.saturating_sub(keep);
                if new_floor > prev_floor
                    && let Ok(y) = u32::try_from(new_floor)
                {
                    self.history_floor = self
                        .terminal
                        .tracked_grid_ref(PointTag::Screen, PointCoord { x: 0, y })
                        .ok();
                }
            }
        }

        self.lines.settle(&self.terminal);

        if let Some(saved) = self.saved_primary.take() {
            self.saved_primary = resize_saved_primary(saved, cols, rows, keep).ok();
        }
    }

    pub(super) fn visible_rows(&self) -> Vec<String> {
        let Ok(sel) = self.active_selection() else {
            return Vec::new();
        };
        let Ok(mut fmt) = Formatter::new(&self.terminal) else {
            return Vec::new();
        };
        if fmt.set_format(Format::Plain).is_err()
            || fmt.set_unwrap(false).is_err()
            || fmt.set_trim(true).is_err()
            || fmt.set_selection(Some(&sel)).is_err()
        {
            return Vec::new();
        }
        let Ok(bytes) = fmt.format() else {
            return Vec::new();
        };
        if bytes.is_empty() {
            return Vec::new();
        }
        String::from_utf8_lossy(&bytes)
            .split('\n')
            .map(str::to_owned)
            .collect()
    }

    #[cfg(test)]
    pub(super) fn contents(&self) -> String {
        let mut rows: Vec<String> = self
            .visible_rows()
            .into_iter()
            .map(|row| row.trim_end().to_owned())
            .collect();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        rows.join("\n")
    }

    pub(super) fn formatted_snapshot(&self) -> Result<Vec<u8>, Error> {
        if self.terminal.active_screen().map_err(vt_err)? == Screen::Alternate {
            return self.format_alternate_snapshot();
        }
        let avail = self.terminal.scrollback_rows().map_err(vt_err)?;
        let floor = self.floor_row();
        let min_start = avail
            .saturating_sub(self.scrollback_rows)
            .max(floor)
            .min(avail);
        format_primary_bounded(
            &self.terminal,
            self.cols,
            self.rows,
            min_start,
            avail,
            SNAPSHOT_EXTRAS,
            SNAPSHOT_MAX_BYTES,
        )
    }

    fn format_alternate_snapshot(&self) -> Result<Vec<u8>, Error> {
        let mut alt = Vec::new();
        let uses_1049 = self
            .terminal
            .mode(Mode::AltScreenSaveCursorClearEnter)
            .unwrap_or(false);
        let alt_enter = if uses_1049 {
            b"\x1b[?1049h".as_slice()
        } else {
            b"\x1b[?47h".as_slice()
        };
        alt.extend_from_slice(alt_enter);
        alt.extend_from_slice(b"\x1b[0m\x1b[H");
        append_non_alt_modes(&self.terminal, &mut alt);
        let body = format_range_vt(
            &self.terminal,
            PointTag::Active,
            0,
            self.cols,
            self.rows,
            SCREEN_BODY_EXTRAS,
        )?;
        alt.extend_from_slice(&body);
        if self.terminal.mode(Mode::KeypadKeys).unwrap_or(false) {
            alt.extend_from_slice(b"\x1b=");
        }
        if alt.len() > SNAPSHOT_MAX_BYTES {
            return Err(Error::conflict(
                "terminal visible screen exceeds snapshot limit",
            ));
        }

        let Some(saved) = &self.saved_primary else {
            return Ok(alt);
        };
        let budget = SNAPSHOT_MAX_BYTES - alt.len();
        let prefix = if saved.full.len() <= budget {
            saved.full.as_slice()
        } else if saved.visible.len() <= budget {
            saved.visible.as_slice()
        } else {
            &[]
        };
        if prefix.is_empty() {
            return Ok(alt);
        }
        let mut combined = Vec::with_capacity(prefix.len() + alt.len());
        combined.extend_from_slice(prefix);
        combined.extend_from_slice(&alt);
        Ok(combined)
    }

    fn capture_primary(&self) -> Result<SavedPrimary, Error> {
        let avail = self.terminal.scrollback_rows().map_err(vt_err)?;
        let floor = self.floor_row();
        let min_start = avail
            .saturating_sub(self.scrollback_rows)
            .max(floor)
            .min(avail);
        let visible = format_range_vt(
            &self.terminal,
            PointTag::Active,
            0,
            self.cols,
            self.rows,
            PRIMARY_UNDER_ALT_EXTRAS,
        )?;
        let full = if min_start < avail {
            format_primary_bounded(
                &self.terminal,
                self.cols,
                self.rows,
                min_start,
                avail,
                PRIMARY_UNDER_ALT_EXTRAS,
                SNAPSHOT_MAX_BYTES,
            )
            .unwrap_or_else(|_| visible.clone())
        } else {
            visible.clone()
        };
        Ok(SavedPrimary {
            full,
            visible,
            cols: self.cols,
            rows: self.rows,
            scrollback_rows: self.scrollback_rows,
        })
    }

    fn floor_row(&self) -> usize {
        self.history_floor
            .as_ref()
            .and_then(|tracked| tracked.point(PointTag::Screen))
            .map_or(0, |coord| coord.y as usize)
    }

    fn active_selection(&self) -> Result<ghostty_vt::Selection, Error> {
        self.terminal
            .select_range(
                PointTag::Active,
                PointCoord { x: 0, y: 0 },
                PointTag::Active,
                PointCoord {
                    x: self.cols.saturating_sub(1),
                    y: u32::from(self.rows.saturating_sub(1)),
                },
                false,
            )
            .map_err(vt_err)
    }
}

fn new_configured_terminal(cols: u16, rows: u16, scrollback: usize) -> Result<Terminal, Error> {
    let mut terminal = Terminal::new(cols, rows, None).map_err(vt_err)?;
    if scrollback == 0 {
        terminal.set_scrollback_bytes(0).map_err(vt_err)?;
        terminal.set_scrollback_lines(0).map_err(vt_err)?;
    } else {
        terminal
            .set_scrollback_bytes(GHOSTTY_SCROLLBACK_MAX_BYTES)
            .map_err(vt_err)?;
        terminal
            .set_scrollback_lines(scrollback.max(GHOSTTY_SCROLLBACK_LINES))
            .map_err(vt_err)?;
    }
    terminal
        .set_default_colors(DEFAULT_FG, DEFAULT_BG, DEFAULT_FG, &DEFAULT_ANSI_16)
        .map_err(vt_err)?;
    Ok(terminal)
}

fn copied_text(write: &ClipboardWrite<'_>) -> Option<Vec<u8>> {
    if write.location() != ClipboardLocation::Standard {
        return None;
    }
    let contents = write.contents();
    if contents.is_empty() {
        return Some(Vec::new());
    }
    contents
        .into_iter()
        .find_map(|(mime, text)| mime.starts_with("text/plain").then_some(text))
}

fn install_effects(
    terminal: &mut Terminal,
    seen: &Arc<Mutex<Seen>>,
    seen_dirty: &Arc<AtomicBool>,
    turns: &Turns,
) -> Result<(), Error> {
    let title_seen = Arc::clone(seen);
    let title_dirty = Arc::clone(seen_dirty);
    let write_seen = Arc::clone(seen);
    let write_dirty = Arc::clone(seen_dirty);
    let scheme_seen = Arc::clone(seen);
    let scheme_dirty = Arc::clone(seen_dirty);

    let copy_seen = Arc::clone(seen);
    let copy_dirty = Arc::clone(seen_dirty);
    let mut effects = Effects {
        title_changed: Some(Box::new(move |title| {
            if let Ok(mut guard) = title_seen.lock() {
                guard.titles.push(title.to_owned());
                title_dirty.store(true, Ordering::Release);
            }
        })),
        write_pty: Some(Box::new(move |bytes| {
            if let Ok(mut guard) = write_seen.lock() {
                let before = guard.requests.len();
                collect_scheme_queries(bytes, &mut guard.requests);
                guard.replies.extend(
                    answers::as_today(bytes)
                        .into_iter()
                        .flat_map(String::into_bytes),
                );
                if guard.requests.len() > before || !guard.replies.is_empty() {
                    write_dirty.store(true, Ordering::Release);
                }
            }
        })),
        color_scheme: Some(Box::new(move || {
            if let Ok(mut guard) = scheme_seen.lock() {
                guard
                    .requests
                    .push(scheme::Request::Ask(scheme::Query::Scheme));
                scheme_dirty.store(true, Ordering::Release);
            }
            None
        })),
        clipboard_write: Some(Box::new(move |write| {
            let Some(text) = copied_text(write) else {
                return (ClipboardWriteResult::Unsupported, false);
            };
            if let Ok(mut guard) = copy_seen.lock() {
                guard.copies.push(text);
                copy_dirty.store(true, Ordering::Release);
            }
            (ClipboardWriteResult::Success, false)
        })),
        clipboard_read: Some(Box::new(|_| None)),
        ..Effects::default()
    };
    turns.listen(&mut effects);
    terminal.set_effects(effects, 0).map_err(vt_err)
}

fn collect_scheme_queries(bytes: &[u8], out: &mut Vec<scheme::Request>) {
    if bytes == b"\x1b[?62;22c" {
        out.push(scheme::Request::Ask(scheme::Query::DeviceAttributes));
        return;
    }
    let mut at = 0;
    while let Some(rest) = bytes.get(at..) {
        let Some(pos) = rest.windows(2).position(|w| w == b"\x1b]") else {
            break;
        };
        let after_osc = at + pos + 2;
        let Some(tail) = bytes.get(after_osc..) else {
            break;
        };
        if tail.starts_with(b"10;rgb:") {
            out.push(scheme::Request::Ask(scheme::Query::Foreground));
        } else if tail.starts_with(b"11;rgb:") {
            out.push(scheme::Request::Ask(scheme::Query::Background));
        }
        at = after_osc;
    }
}

fn format_range_vt(
    terminal: &Terminal,
    start_tag: PointTag,
    start_y: u32,
    cols: u16,
    rows: u16,
    extras: Extras,
) -> Result<Vec<u8>, Error> {
    let sel = terminal
        .select_range(
            start_tag,
            PointCoord { x: 0, y: start_y },
            PointTag::Active,
            PointCoord {
                x: cols.saturating_sub(1),
                y: u32::from(rows.saturating_sub(1)),
            },
            false,
        )
        .map_err(vt_err)?;
    let mut fmt = Formatter::new(terminal).map_err(vt_err)?;
    fmt.set_format(Format::Vt).map_err(vt_err)?;
    fmt.set_unwrap(false).map_err(vt_err)?;
    fmt.set_trim(false).map_err(vt_err)?;
    fmt.set_extras(extras).map_err(vt_err)?;
    fmt.set_selection(Some(&sel)).map_err(vt_err)?;
    fmt.format().map_err(vt_err)
}

fn format_primary_bounded(
    terminal: &Terminal,
    cols: u16,
    rows: u16,
    min_start: usize,
    avail: usize,
    extras: Extras,
    max_bytes: usize,
) -> Result<Vec<u8>, Error> {
    let with_keypad = |mut data: Vec<u8>| {
        if extras & EXTRA_MODES != 0 && terminal.mode(Mode::KeypadKeys).unwrap_or(false) {
            data.extend_from_slice(b"\x1b=");
        }
        data
    };

    let start_u32 = u32::try_from(min_start).unwrap_or(u32::MAX);
    let candidate = with_keypad(format_range_vt(
        terminal,
        PointTag::Screen,
        start_u32,
        cols,
        rows,
        extras,
    )?);
    if candidate.len() <= max_bytes {
        return Ok(candidate);
    }

    let visible = with_keypad(format_range_vt(
        terminal,
        PointTag::Active,
        0,
        cols,
        rows,
        extras,
    )?);
    if visible.len() > max_bytes {
        return Err(Error::conflict(
            "terminal visible screen exceeds snapshot limit",
        ));
    }
    if min_start >= avail {
        return Ok(visible);
    }

    let mut lo = min_start + 1;
    let mut hi = avail;
    let mut best = visible;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let mid_u32 = u32::try_from(mid).unwrap_or(u32::MAX);
        let attempt = with_keypad(format_range_vt(
            terminal,
            PointTag::Screen,
            mid_u32,
            cols,
            rows,
            extras,
        )?);
        if attempt.len() <= max_bytes {
            best = attempt;
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Ok(best)
}

fn resize_saved_primary(
    saved: SavedPrimary,
    new_cols: u16,
    new_rows: u16,
    keep: usize,
) -> Result<SavedPrimary, Error> {
    let mut temp = new_configured_terminal(saved.cols, saved.rows, saved.scrollback_rows)?;
    temp.vt_write(&saved.full);
    temp.resize(new_cols, new_rows, 0, 0).map_err(vt_err)?;
    if keep == 0 {
        let _ = temp.set_scrollback_bytes(0);
        let _ = temp.set_scrollback_lines(0);
    }
    let avail = temp.scrollback_rows().map_err(vt_err)?;
    let min_start = avail.saturating_sub(keep);
    let visible = format_range_vt(
        &temp,
        PointTag::Active,
        0,
        new_cols,
        new_rows,
        PRIMARY_UNDER_ALT_EXTRAS,
    )?;
    let full = format_primary_bounded(
        &temp,
        new_cols,
        new_rows,
        min_start,
        avail,
        PRIMARY_UNDER_ALT_EXTRAS,
        SNAPSHOT_MAX_BYTES,
    )
    .unwrap_or_else(|_| visible.clone());
    Ok(SavedPrimary {
        full,
        visible,
        cols: new_cols,
        rows: new_rows,
        scrollback_rows: keep,
    })
}

fn append_non_alt_modes(terminal: &Terminal, out: &mut Vec<u8>) {
    use std::io::Write as _;

    const MODES: &[(Mode, bool, u16, bool)] = &[
        (Mode::Insert, true, 4, false),
        (Mode::Linefeed, true, 20, false),
        (Mode::CursorKeys, false, 1, false),
        (Mode::ReverseColors, false, 5, false),
        (Mode::Origin, false, 6, false),
        (Mode::Wraparound, false, 7, true),
        (Mode::MouseEventX10, false, 9, false),
        (Mode::CursorBlinking, false, 12, false),
        (Mode::CursorVisible, false, 25, true),
        (Mode::ReverseWrap, false, 45, false),
        (Mode::KeypadKeys, false, 66, false),
        (Mode::LeftRightMargin, false, 69, false),
        (Mode::MouseEventNormal, false, 1000, false),
        (Mode::MouseEventButton, false, 1002, false),
        (Mode::MouseEventAny, false, 1003, false),
        (Mode::FocusEvent, false, 1004, false),
        (Mode::MouseFormatUtf8, false, 1005, false),
        (Mode::MouseFormatSgr, false, 1006, false),
        (Mode::MouseAlternateScroll, false, 1007, true),
        (Mode::MouseFormatUrxvt, false, 1015, false),
        (Mode::MouseFormatSgrPixels, false, 1016, false),
        (Mode::BracketedPaste, false, 2004, false),
        (Mode::SynchronizedOutput, false, 2026, false),
        (Mode::GraphemeCluster, false, 2027, false),
        (Mode::ReportColorScheme, false, 2031, false),
        (Mode::InBandSizeReports, false, 2048, false),
    ];

    for &(mode, ansi, code, default_val) in MODES {
        if let Ok(current) = terminal.mode(mode)
            && current != default_val
        {
            let prefix = if ansi { "" } else { "?" };
            let suffix = if current { 'h' } else { 'l' };
            let _ = write!(out, "\x1b[{prefix}{code}{suffix}");
        }
    }
}

fn vt_err(err: ghostty_vt::Error) -> Error {
    Error::internal(format!("ghostty-vt: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SNAPSHOT_SCROLLBACK;
    use ghostty_vt::{RenderState, StyleColor};

    fn x9270_stream(seed_init: u32) -> Vec<Vec<u8>> {
        let mut seed = seed_init;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u8
        };
        let mut chunks = Vec::new();
        for i in 0..18u8 {
            let (r, g, b) = (next(), next(), next());
            let (br, bg, bb) = (next(), next(), next());
            let chunk = match i % 4 {
                0 => format!(
                    "\x1b[1;38;2;{r};{g};{b};48;2;{br};{bg};{bb}mline-{i:02} 漢\x1b[0m plain\r\n"
                ),
                1 => format!(
                    "  \x1b[2;7;38;2;{r};{g};{b}mindented-{i:02} \x1b[48;2;{br};{bg};{bb}m\x1b[K\x1b[0m\r\n"
                ),
                2 => format!("\x1b[3;4;38;2;{r};{g};{b}mtrailing-{i:02}\r\n"),
                _ => format!("\x1b[0mdefault-{i:02} \x1b[1;32mbold\x1b[0m\r\n"),
            };
            chunks.push(chunk.into_bytes());
        }
        chunks.push(b"\x1b[38;2;200;120;40mnormal-bottom".to_vec());

        chunks.push(b"\x1b[?1049h\x1b[?25l\x1b[?2004h".to_vec());
        chunks.push(b"\x1b[?1h\x1b[?1000h\x1b[?1006h".to_vec());
        chunks.push(b"\x1b[2J\x1b[H\x1b[1;38;2;120;200;255magy alt header\x1b[0m".to_vec());
        chunks.push(b"\x1b[4;3H\x1b[48;2;40;50;60mstatus bar\x1b[K\x1b[0m".to_vec());
        chunks.push(b"\x1b[?1002h\x1b[6;1Halt-body".to_vec());

        chunks.push(b"\x1b[?1002l\x1b[?1006l\x1b[?1l\x1b[?2004l\x1b[?25h\x1b[?1049l".to_vec());
        chunks.push(b" continued\r\n\x1b[1;38;2;255;90;30mafter-alt-1\x1b[0m\r\n".to_vec());
        chunks.push(b"\x1b[48;2;10;30;90m\x1b[38;2;240;240;240mafter-alt-2\x1b[0m\r\n".to_vec());
        chunks.push(b"final-plain-line".to_vec());
        chunks
    }

    fn assert_ghostty_state_eq(context: &str, actual: &GhosttyScreen, expected: &GhosttyScreen) {
        let a = &actual.terminal;
        let e = &expected.terminal;
        assert_eq!(
            (
                a.active_screen().unwrap(),
                a.mode(Mode::CursorKeys).unwrap(),
                a.mode(Mode::KeypadKeys).unwrap(),
                a.mode(Mode::BracketedPaste).unwrap(),
                a.mode(Mode::MouseEventNormal).unwrap(),
                a.mode(Mode::MouseEventButton).unwrap(),
                a.mode(Mode::MouseEventAny).unwrap(),
                a.mode(Mode::MouseFormatSgr).unwrap(),
                a.cursor().unwrap().visible,
                (a.cursor().unwrap().x, a.cursor().unwrap().y),
            ),
            (
                e.active_screen().unwrap(),
                e.mode(Mode::CursorKeys).unwrap(),
                e.mode(Mode::KeypadKeys).unwrap(),
                e.mode(Mode::BracketedPaste).unwrap(),
                e.mode(Mode::MouseEventNormal).unwrap(),
                e.mode(Mode::MouseEventButton).unwrap(),
                e.mode(Mode::MouseEventAny).unwrap(),
                e.mode(Mode::MouseFormatSgr).unwrap(),
                e.cursor().unwrap().visible,
                (e.cursor().unwrap().x, e.cursor().unwrap().y),
            ),
            "{context} modes and cursor",
        );

        let mut rs_a = RenderState::new().unwrap();
        let mut rs_e = RenderState::new().unwrap();
        rs_a.update(a).unwrap();
        rs_e.update(e).unwrap();
        let rows_a = rs_a.rows().unwrap();
        let rows_e = rs_e.rows().unwrap();
        assert_eq!(rows_a.len(), rows_e.len(), "{context} row count");
        for (row_idx, (ra, re)) in rows_a.iter().zip(rows_e.iter()).enumerate() {
            assert_eq!(
                ra.cells.len(),
                re.cells.len(),
                "{context} row {row_idx} cols"
            );
            for (col_idx, (ca, ce)) in ra.cells.iter().zip(re.cells.iter()).enumerate() {
                fn norm(s: &str) -> &str {
                    if s == " " { "" } else { s }
                }
                type CellKey<'a> = (
                    &'a str,
                    Option<Rgb>,
                    Option<Rgb>,
                    bool,
                    bool,
                    bool,
                    ghostty_vt::UnderlineStyle,
                    bool,
                    ghostty_vt::Wide,
                );
                fn style_key(c: &ghostty_vt::Cell) -> CellKey<'_> {
                    (
                        norm(&c.text),
                        c.fg,
                        c.bg,
                        c.style.bold,
                        c.style.faint,
                        c.style.italic,
                        c.style.underline,
                        c.style.inverse,
                        c.wide,
                    )
                }
                assert_eq!(
                    style_key(ca),
                    style_key(ce),
                    "{context} cell ({row_idx}, {col_idx}): actual={ca:?} expected={ce:?}"
                );
            }
        }
        assert_eq!(
            a.scrollback_rows().unwrap(),
            e.scrollback_rows().unwrap(),
            "{context} scrollback row count"
        );
    }

    #[test]
    fn x9270_ghostty_formatted_snapshot_matches_live_stream_at_every_chunk_boundary() {
        let (rows, cols) = (8, 48);
        for seed in [0x9270_u32, 0x51a7_u32] {
            let chunks = x9270_stream(seed);
            let mut reference = GhosttyScreen::new(rows, cols, SNAPSHOT_SCROLLBACK).unwrap();
            for chunk in &chunks {
                reference.feed_seen(chunk);
            }

            let mut prefix = GhosttyScreen::new(rows, cols, SNAPSHOT_SCROLLBACK).unwrap();
            for k in 0..=chunks.len() {
                if k > 0 {
                    prefix.feed_seen(&chunks[k - 1]);
                }
                let snapshot = prefix.formatted_snapshot().unwrap();
                assert!(snapshot.len() <= SNAPSHOT_MAX_BYTES);

                let mut restored = GhosttyScreen::new(rows, cols, SNAPSHOT_SCROLLBACK).unwrap();
                restored.feed_seen(&snapshot);
                assert_ghostty_state_eq(
                    &format!("seed={seed:#x} cut={k} at-cut"),
                    &restored,
                    &prefix,
                );

                for tail in &chunks[k..] {
                    restored.feed_seen(tail);
                }
                assert_ghostty_state_eq(
                    &format!("seed={seed:#x} cut={k} final"),
                    &restored,
                    &reference,
                );
            }
        }
    }

    #[test]
    fn gt1_ghostty_snapshot_preserves_palette_index_style() {
        let mut screen = GhosttyScreen::new(6, 20, 100).unwrap();
        screen.feed_seen(b"\x1b[31mred\x1b[0m");
        let snapshot = screen.formatted_snapshot().unwrap();
        let mut restored = GhosttyScreen::new(6, 20, 100).unwrap();
        restored.feed_seen(&snapshot);
        let mut rs = RenderState::new().unwrap();
        rs.update(&restored.terminal).unwrap();
        let rows = rs.rows().unwrap();
        assert_eq!(rows[0].cells[0].style.fg, Some(StyleColor::Palette(1)));
    }
}
