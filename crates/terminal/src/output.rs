use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::sync::Arc;

use contracts::terminal::{Match, Read, Screen, Search};
use regex::RegexBuilder;

use crate::Error;
use vt100::Callbacks;

pub(crate) const LOG_BYTES: usize = 1_048_576;
pub(crate) const REPLY_BYTES: usize = 16_384;
pub(crate) const REPLY_LINES: usize = 200;
const MATCH_CHARS: usize = 400;
const MATCHES: usize = 50;
const MATCH_OVERHEAD: usize = 32;
const PATTERN_BYTES: usize = 1024 * 1024;
const ROWS: u16 = 32;
const COLS: u16 = 200;

#[derive(Default)]
pub(crate) struct Log {
    bytes: VecDeque<u8>,
    end: u64,
    checkpoint: Option<Box<Replay>>,
}

impl Log {
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        let keep = chunk.len().min(LOG_BYTES);
        let discard = chunk.len() - keep;
        let extra = self.bytes.len().saturating_sub(LOG_BYTES - keep);
        if extra > 0 || discard > 0 {
            let mut offset = self.start();
            let checkpoint = self.checkpoint.get_or_insert_with(Box::default);
            let mut left = extra;
            let (head, tail) = self.bytes.as_slices();
            for slice in [head, tail] {
                let take = slice.len().min(left);
                checkpoint.absorb(crate::within(slice, ..take), offset);
                offset += take as u64;
                left -= take;
            }
            self.bytes.drain(..extra);
            checkpoint.absorb(crate::within(chunk, ..discard), offset);
        }
        let needed = self.bytes.len() + keep;
        if needed > self.bytes.capacity() {
            self.bytes
                .reserve_exact(needed.next_power_of_two() - self.bytes.len());
        }
        self.bytes.extend(crate::within(chunk, discard..));
        self.end += chunk.len() as u64;
    }

    pub(crate) fn end(&self) -> u64 {
        self.end
    }

    pub(crate) fn start(&self) -> u64 {
        self.end - self.bytes.len() as u64
    }

    pub(crate) fn slice(&self, from: u64, to: u64) -> Arc<[u8]> {
        let skip = from.saturating_sub(self.start()) as usize;
        let take = to.saturating_sub(from) as usize;
        match self.parts(skip, take) {
            [only, []] | [[], only] => Arc::from(only),
            parts => Arc::from(parts.concat()),
        }
    }

    fn parts(&self, skip: usize, take: usize) -> [&[u8]; 2] {
        let (head, tail) = self.bytes.as_slices();
        let first = crate::within(head, skip..skip.saturating_add(take).min(head.len()));
        let second_skip = skip.saturating_sub(head.len());
        let left = take - first.len().min(take);
        [
            first,
            crate::within(
                tail,
                second_skip..second_skip.saturating_add(left).min(tail.len()),
            ),
        ]
    }

    pub(crate) fn raw(&self, after: u64) -> Result<Vec<u8>, Error> {
        if after > self.end {
            return Err(Error::InvalidParams(
                "after is beyond the output end".into(),
            ));
        }
        if after < self.start() {
            return Ok(Vec::new());
        }
        Ok(self
            .parts(after.saturating_sub(self.start()) as usize, usize::MAX)
            .concat())
    }

    pub(crate) fn from(&self, after: u64) -> Result<Window, Error> {
        if after > self.end {
            return Err(Error::InvalidParams(format!(
                "after {after} is beyond the end of the output, {}",
                self.end
            )));
        }
        let from = after.max(self.start());
        Ok(Window {
            from,
            start: self.start(),
            end: self.end,
            bytes: if from < self.end {
                self.parts(0, usize::MAX).concat()
            } else {
                Vec::new()
            },
            checkpoint: self.checkpoint.clone(),
        })
    }
}

pub(crate) struct Window {
    from: u64,
    start: u64,
    end: u64,
    bytes: Vec<u8>,
    checkpoint: Option<Box<Replay>>,
}

impl Window {
    pub(crate) fn start(&self) -> u64 {
        self.start
    }

    fn each_line(&self, sink: &mut dyn FnMut(Line) -> ControlFlow<()>) {
        if self.from >= self.end {
            return;
        }
        let mut replay = self.checkpoint.clone().unwrap_or_default();
        replay.resync();
        let mut rows = Rows::new(self.from, self.end, sink);
        for (index, byte) in self.bytes.iter().enumerate() {
            let at = self.start + index as u64 + 1;
            replay.feed(*byte, at, (at > self.from).then_some(&mut rows));
            if rows.stopped {
                return;
            }
        }
        replay.finish(&mut rows);
    }
}

pub(crate) fn cap(max: Option<u32>) -> Result<usize, Error> {
    match max {
        None => Ok(REPLY_BYTES),
        Some(max) if max >= 1 && max as usize <= REPLY_BYTES => Ok(max as usize),
        Some(max) => Err(Error::InvalidParams(format!(
            "max must be from 1 to {REPLY_BYTES}, not {max}"
        ))),
    }
}

struct Line {
    start: u64,
    end: u64,
    cells: Vec<(char, u64)>,
    newline: bool,
}

impl Line {
    fn text(&self) -> String {
        self.cells.iter().map(|(c, _)| *c).collect()
    }
}

const START_SHIFT: u32 = 17;
const VISITED: u64 = 1 << 16;
const SERIAL: u64 = 0xffff;

#[derive(Clone, Default)]
struct Marks {
    at: u64,
    line_start: u64,
    serial: u64,
    absorbing: bool,
}

impl Marks {
    fn tag(&mut self, start: u64, visited: bool) -> u64 {
        self.serial = (self.serial + 1) & SERIAL;
        start << START_SHIFT | if visited { VISITED } else { 0 } | self.serial
    }

    fn visit(&mut self, screen: &mut vt100::Screen) {
        let (row, _) = screen.cursor_position();
        let tag = match screen.row_source(row) {
            Some(tag) if tag & VISITED != 0 => return,
            Some(tag) => self.line_start << START_SHIFT | VISITED | tag & SERIAL,
            None => self.tag(self.line_start, true),
        };
        screen.set_row_source(row, Some(tag));
    }
}

impl Callbacks for Marks {
    fn text(&mut self, screen: &mut vt100::Screen, _: char) {
        if self.absorbing {
            return;
        }
        self.visit(screen);
        let (row, col) = screen.cursor_position();
        let Some(mut col) = col.checked_sub(1) else {
            return;
        };
        if col > 0
            && screen
                .cell(row, col)
                .is_some_and(vt100::Cell::is_wide_continuation)
        {
            col -= 1;
        }
        screen.set_cell_source(row, col, Some(self.at));
    }

    fn control(&mut self, screen: &mut vt100::Screen, byte: u8) {
        if matches!(byte, 10..=12) {
            self.line_start = self.at;
            self.visit(screen);
        }
    }
}

#[derive(Clone)]
struct Replay {
    parser: vt100::Parser<Marks>,
    top: Option<u64>,
    alt: bool,
}

impl Default for Replay {
    fn default() -> Self {
        let mut replay = Self {
            parser: vt100::Parser::new_with_callbacks(
                ROWS,
                COLS,
                usize::from(ROWS),
                Marks::default(),
            ),
            top: None,
            alt: false,
        };
        let first = replay.parser.callbacks_mut().tag(0, true);
        replay.parser.screen_mut().set_row_source(0, Some(first));
        replay.tag_rows();
        replay
    }
}

impl Replay {
    fn absorb(&mut self, bytes: &[u8], first: u64) {
        let mut done = 0;
        self.parser.callbacks_mut().absorbing = true;
        while done < bytes.len() {
            let end = crate::within(bytes, done..)
                .iter()
                .position(|byte| matches!(byte, 10..=12))
                .map_or(bytes.len(), |line_feed| done + line_feed + 1);
            self.parser.callbacks_mut().at = first + end as u64;
            self.parser.process(crate::within(bytes, done..end));
            done = end;
        }
        self.parser.callbacks_mut().absorbing = false;
    }

    fn resync(&mut self) {
        self.alt = self.parser.screen().alternate_screen();
        self.tag_rows();
    }

    fn feed(&mut self, byte: u8, at: u64, rows: Option<&mut Rows>) {
        self.parser.callbacks_mut().at = at;
        self.parser.process(&[byte]);
        let screen = self.parser.screen();
        let (alt, top) = (screen.alternate_screen(), screen.row_source(0));
        if alt == self.alt && top == self.top {
            return;
        }
        if let (Some(rows), Some(old), false, false) = (rows, self.top, alt, self.alt) {
            self.read_history(old, rows);
        }
        self.alt = alt;
        self.tag_rows();
    }

    fn read_history(&mut self, old: u64, rows: &mut Rows) {
        let depth = (1..=usize::from(ROWS)).find(|&back| {
            self.parser.screen_mut().set_scrollback(back);
            self.parser.screen().row_source(0) == Some(old)
        });
        for back in (1..=depth.unwrap_or(0)).rev() {
            self.parser.screen_mut().set_scrollback(back);
            rows.push(self.parser.screen(), 0, false);
        }
        self.parser.screen_mut().set_scrollback(0);
    }

    fn tag_rows(&mut self) {
        for row in 0..ROWS {
            if self.parser.screen().row_source(row).is_none() {
                let tag = self.parser.callbacks_mut().tag(0, false);
                self.parser.screen_mut().set_row_source(row, Some(tag));
            }
        }
        self.top = self.parser.screen().row_source(0);
    }

    fn finish(&self, rows: &mut Rows) {
        let screen = self.parser.screen();
        let (cursor, _) = screen.cursor_position();
        let text = (0..ROWS).rev().find(|&row| {
            (0..COLS).any(|col| screen.cell(row, col).is_some_and(vt100::Cell::has_contents))
        });
        let last = text.map_or(cursor, |text| text.max(cursor));
        for row in 0..=last {
            rows.push(screen, row, row == last);
        }
        rows.close();
    }
}

#[derive(Clone, Copy)]
enum Slot {
    Gap,
    Char(char, u64),
}

struct Rows<'a> {
    from: u64,
    end: u64,
    sink: &'a mut dyn FnMut(Line) -> ControlFlow<()>,
    open: Vec<Slot>,
    open_start: Option<u64>,
    parked: Option<(Line, bool)>,
    floor: u64,
    stopped: bool,
}

impl<'a> Rows<'a> {
    fn new(from: u64, end: u64, sink: &'a mut dyn FnMut(Line) -> ControlFlow<()>) -> Self {
        Self {
            from,
            end,
            sink,
            open: Vec::new(),
            open_start: None,
            parked: None,
            floor: from,
            stopped: false,
        }
    }

    fn push(&mut self, screen: &vt100::Screen, row: u16, last: bool) {
        if self.stopped {
            return;
        }
        let start = screen.row_source(row).map_or(0, |tag| tag >> START_SHIFT);
        self.open_start.get_or_insert(start);
        let base = self.open.len();
        for col in 0..COLS {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            match cell.source() {
                Some(at) if at > self.from && cell.has_contents() => {
                    self.open
                        .extend(cell.contents().chars().map(|c| Slot::Char(c, at)));
                }
                _ => self.open.push(Slot::Gap),
            }
        }
        while self.open.len() > base && matches!(self.open.last(), Some(Slot::Gap)) {
            self.open.pop();
        }
        if last || !screen.row_wrapped(row) {
            self.finish(!last, last);
        }
    }

    fn finish(&mut self, newline: bool, last: bool) {
        let raw = self.open_start.take().unwrap_or(0);
        let slots = std::mem::take(&mut self.open);
        let before = raw < self.from;
        let written = slots.iter().any(|slot| matches!(slot, Slot::Char(..)));
        let nothing = last && !written && (before || raw >= self.end);
        let start = raw.max(self.floor);
        if let Some((mut parked, ghost)) = self.parked.take()
            && !(ghost && raw <= self.from)
        {
            parked.end = if nothing { self.end } else { start };
            self.emit(parked);
        }
        if nothing {
            return;
        }
        let mut cells = Vec::with_capacity(slots.len());
        let (mut gaps, mut after) = (0, start);
        for slot in slots {
            match slot {
                Slot::Gap => gaps += 1,
                Slot::Char(c, at) => {
                    if !(before && cells.is_empty()) {
                        cells.extend(std::iter::repeat_n((' ', after), gaps));
                    }
                    (gaps, after) = (0, at);
                    cells.push((c, at));
                    self.floor = self.floor.max(at);
                }
            }
        }
        self.floor = self.floor.max(start);
        let line = Line {
            start,
            end: self.end,
            cells,
            newline,
        };
        self.parked = Some((line, before && !written));
    }

    fn close(&mut self) {
        if let Some((parked, _)) = self.parked.take() {
            self.emit(parked);
        }
    }

    fn emit(&mut self, line: Line) {
        if !self.stopped && (self.sink)(line).is_break() {
            self.stopped = true;
        }
    }
}

pub(crate) fn read(window: &Window, cap: usize) -> Read {
    let mut text = String::new();
    let mut next = window.from;
    let mut truncated = false;
    let mut count = 0;
    window.each_line(&mut |line| {
        if count == REPLY_LINES {
            truncated = true;
            return ControlFlow::Break(());
        }
        count += 1;
        let mut piece = line.text();
        if line.newline {
            piece.push('\n');
        }
        if text.len() + piece.len() <= cap {
            text.push_str(&piece);
            next = line.end;
            return ControlFlow::Continue(());
        }
        truncated = true;
        if text.is_empty() {
            let mut used = 0;
            for (c, after) in &line.cells {
                used += c.len_utf8();
                if used > cap {
                    break;
                }
                text.push(*c);
                next = next.max(*after);
            }
        }
        ControlFlow::Break(())
    });
    Read {
        from: window.from,
        next,
        text,
        truncated,
        truncated_before: None,
    }
}

pub(crate) fn search(window: &Window, pattern: &str, cap: usize) -> Result<Search, Error> {
    let regex = RegexBuilder::new(pattern)
        .size_limit(PATTERN_BYTES)
        .build()
        .map_err(|err| match err {
            regex::Error::CompiledTooBig(_) => Error::InvalidParams(
                "pattern is too large once compiled; use fewer or smaller repeats, or (?-u)\\W for ASCII"
                    .to_owned(),
            ),
            err => Error::InvalidParams(format!("pattern is not a usable regular expression: {err}")),
        })?;
    let mut matches = Vec::new();
    let mut used = 0;
    let mut stopped_at = None;
    window.each_line(&mut |line| {
        let text = line.text();
        if !regex.is_match(&text) {
            return ControlFlow::Continue(());
        }
        let text: String = text.chars().take(MATCH_CHARS).collect();
        if !matches.is_empty()
            && (matches.len() == MATCHES || used + text.len() + MATCH_OVERHEAD > cap)
        {
            stopped_at = Some(line.start);
            return ControlFlow::Break(());
        }
        used += text.len() + MATCH_OVERHEAD;
        matches.push(Match {
            offset: line.start,
            text,
        });
        ControlFlow::Continue(())
    });
    Ok(Search {
        matches,
        truncated: stopped_at.is_some(),
        next: stopped_at.unwrap_or(window.end),
    })
}

pub(crate) fn screen(cols: u16, rows: u16, offset: u64, shown: Vec<String>, cap: usize) -> Screen {
    let mut lines: Vec<String> = shown
        .into_iter()
        .map(|row| row.trim_end().to_owned())
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let mut used = 0;
    let keep = lines
        .iter()
        .take_while(|row| {
            used += row.len() + 1;
            used <= cap
        })
        .count();
    let truncated = keep < lines.len();
    lines.truncate(keep);
    Screen {
        cols,
        rows,
        offset,
        lines,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_log(lines: &[&str]) -> Log {
        let mut log = Log::default();
        for line in lines {
            log.push(format!("{line}\r\n").as_bytes());
        }
        log
    }

    #[test]
    fn ts11928a_a_short_pattern_with_bounded_unicode_repeats_searches() {
        let log = search_log(&["picked B", "B", "other"]);
        let found = search(
            &log.from(0).unwrap(),
            r"picked B|^\W{0,4}B\W{0,3}$",
            REPLY_BYTES,
        )
        .unwrap();
        assert_eq!(found.matches.len(), 2);
    }

    #[test]
    fn ts11928b_an_oversized_pattern_is_refused_as_too_large_with_a_way_to_shrink_it() {
        let log = search_log(&["B"]);
        let window = log.from(0).unwrap();
        let Err(Error::InvalidParams(message)) =
            search(&window, r"(\W{0,1000}){0,1000}", REPLY_BYTES)
        else {
            panic!("expected InvalidParams");
        };
        assert!(message.contains("too large once compiled"), "{message}");
        assert!(message.contains("(?-u)"), "{message}");
        assert!(!message.contains("not a usable"), "{message}");
        let Err(Error::InvalidParams(syntax)) = search(&window, "(", REPLY_BYTES) else {
            panic!("expected InvalidParams");
        };
        assert!(syntax.starts_with("pattern is not a usable regular expression"));
    }

    #[test]
    fn x5639a_ring_storage_grows_only_when_output_arrives() {
        let mut log = Log::default();
        log.push(b"");
        assert_eq!(log.bytes.capacity(), 0);
        assert!(log.checkpoint.is_none());
        log.push(&[b'x'; 8192]);
        assert!((8192..LOG_BYTES).contains(&log.bytes.capacity()));
        assert!(log.checkpoint.is_none());
        let mut uneven = Log::default();
        for _ in 0..258 {
            uneven.push(&[0; 4093]);
            assert!(uneven.bytes.capacity() <= LOG_BYTES);
        }
    }

    fn assert_suffix(log: &Log, input: &[u8]) {
        let retained = input.len().min(LOG_BYTES);
        assert!(
            log.bytes.capacity() <= LOG_BYTES,
            "capacity {}",
            log.bytes.capacity()
        );
        assert_eq!(log.end(), input.len() as u64);
        assert_eq!(log.start(), (input.len() - retained) as u64);
        let expected = &input[input.len() - retained..];
        let (head, tail) = log.bytes.as_slices();
        assert_eq!(head, &expected[..head.len()]);
        assert_eq!(tail, &expected[head.len()..]);
    }

    #[test]
    fn x5639a_repeated_wraps_keep_the_exact_suffix_within_capacity() {
        let mut log = Log::default();
        let mut input = Vec::new();
        for index in 0..513 {
            let mut chunk = vec![b'x'; 8192];
            chunk[..8].copy_from_slice(format!("{index:08x}").as_bytes());
            input.extend(&chunk);
            log.push(&chunk);
            assert_suffix(&log, &input);
            if index == 128 {
                assert_eq!((log.start(), log.end()), (8192, 1_056_768));
            }
        }
    }

    #[test]
    fn x5639a_oversized_chunks_keep_only_the_bounded_suffix() {
        for wrapped in [false, true] {
            let mut log = Log::default();
            let mut input = Vec::new();
            if wrapped {
                for _ in 0..129 {
                    input.extend([b'x'; 8192]);
                    log.push(&[b'x'; 8192]);
                }
                let (head, tail) = log.bytes.as_slices();
                assert!(!head.is_empty() && !tail.is_empty());
            }
            for size in [LOG_BYTES + 17, 2 * LOG_BYTES + 31] {
                let chunk: Vec<_> = (0..size).map(|n| b'a' + (n % 26) as u8).collect();
                input.extend(&chunk);
                log.push(&chunk);
                assert_suffix(&log, &input);
            }
        }
    }

    #[test]
    fn x5639b_eviction_preserves_exact_replay() {
        assert_eviction_replay(false);
    }

    #[test]
    fn x5639b_oversized_prefix_preserves_exact_replay() {
        assert_eviction_replay(true);
    }

    fn assert_eviction_replay(oversized: bool) {
        let scene = b"\x1b[31mred\x1b]0;ti\x07\xc3\xa9!\r\nlast\xff";
        for (cut, first) in [(2, "redé!"), (10, "é!"), (16, "é!")] {
            let mut log = Log::default();
            let mut input = Vec::new();
            for _ in 0..129 {
                log.push(&[0; 8192]);
                input.extend([0; 8192]);
            }
            let (head, tail) = log.bytes.as_slices();
            assert!(!head.is_empty() && !tail.is_empty());
            let mut chunk = b"old\r\x1b[2K".to_vec();
            if oversized {
                chunk.resize(LOG_BYTES + 37, 0);
            }
            let scene_start = input.len() + chunk.len();
            chunk.extend(scene);
            chunk.resize(chunk.len() + LOG_BYTES + cut - scene.len(), 0);
            if oversized {
                log.push(&chunk);
            } else {
                chunk.chunks(4093).for_each(|part| log.push(part));
            }
            input.extend(chunk);
            assert_suffix(&log, &input);
            assert_eq!(log.start(), (scene_start + cut) as u64);
            let next_line = (scene_start + 20) as u64;
            let page = read(&log.from(0).unwrap(), first.len() + 1);
            assert_eq!(
                (page.from, page.next, page.text, page.truncated),
                (log.start(), next_line, format!("{first}\n"), true)
            );
            let tail = read(&log.from(next_line).unwrap(), REPLY_BYTES);
            assert_eq!(
                (tail.from, tail.next, tail.text, tail.truncated),
                (next_line, log.end(), "last�".into(), false)
            );
            let found = search(&log.from(0).unwrap(), ".", first.len() + MATCH_OVERHEAD).unwrap();
            assert_eq!(found.matches.len(), 1);
            assert_eq!(
                (found.matches[0].offset, found.matches[0].text.as_str()),
                (log.start(), first)
            );
            assert_eq!((found.next, found.truncated), (next_line, true));
            let found = search(&log.from(found.next).unwrap(), ".", REPLY_BYTES).unwrap();
            assert_eq!(found.matches.len(), 1);
            assert_eq!(
                (found.matches[0].offset, found.matches[0].text.as_str()),
                (next_line, "last�")
            );
            assert_eq!((found.next, found.truncated), (log.end(), false));
            let empty = read(&log.from(log.end()).unwrap(), REPLY_BYTES);
            assert_eq!(
                (empty.from, empty.next, empty.text, empty.truncated),
                (log.end(), log.end(), String::new(), false)
            );
            assert!(log.from(log.end() + 1).is_err());
            log.push(b"\x1b[");
            input.extend(b"\x1b[");
            let window = log.from(0).unwrap();
            let mut replay = window.checkpoint.unwrap();
            replay.resync();
            replay.parser.process(&window.bytes);
            let mut reference = vt100::Parser::new(ROWS, COLS, usize::from(ROWS));
            reference.process(&input);
            replay.parser.process(b"2D!\x1b[0m");
            reference.process(b"2D!\x1b[0m");
            assert_eq!(
                replay.parser.screen().contents_formatted(),
                reference.screen().contents_formatted()
            );
            assert_eq!(
                replay.parser.screen().cursor_position(),
                reference.screen().cursor_position()
            );
        }
    }

    fn evicted_log(scene: &[u8], cut: usize) -> (Log, u64) {
        const FILLER: usize = 7;
        let evicted = FILLER + cut;
        let tail = LOG_BYTES + evicted - FILLER - scene.len();
        let mut bytes = b"f".repeat(FILLER - 2);
        bytes.extend(b"\r\n");
        bytes.extend(scene);
        bytes.extend(b"z\r\n".repeat(tail / 3));
        bytes.extend(match tail % 3 {
            0 => &b""[..],
            1 => b"\n",
            _ => b"\r\n",
        });
        assert_eq!(bytes.len(), LOG_BYTES + evicted);
        let mut log = Log::default();
        bytes.chunks(4093).for_each(|chunk| log.push(chunk));
        (log, evicted as u64)
    }

    #[test]
    fn x14_a_prefix_evicted_inside_an_escape_or_character_is_replayed_by_the_parser() {
        let scene = "\x1b[31mred\x1b]0;ti\x07é!\r\n".as_bytes();
        for (cut, shown) in [
            (0, "red\u{e9}!"),
            (2, "red\u{e9}!"),
            (6, "ed\u{e9}!"),
            (10, "\u{e9}!"),
            (16, "\u{e9}!"),
            (17, "!"),
        ] {
            let (log, evicted) = evicted_log(scene, cut);
            assert_eq!(log.start(), evicted, "{cut}");
            let got = read(&log.from(0).unwrap(), REPLY_BYTES);
            assert_eq!(got.from, evicted, "{cut}");
            assert!(got.truncated, "{cut}");
            let head = format!("{shown}\nz\nz\n");
            assert!(got.text.starts_with(&head), "{cut}: {:?}", &got.text[..16]);
            let found = search(&log.from(0).unwrap(), "^z$", REPLY_BYTES).unwrap();
            assert_eq!(found.matches[0].offset, evicted + 20 - cut as u64, "{cut}");
        }
    }

    fn full_wrapped_log() -> (Log, Vec<u8>) {
        let mut input = Vec::new();
        let mut log = Log::default();
        for n in 0..300u32 {
            let chunk: Vec<u8> = (0..4093)
                .map(|i| (n as usize * 7 + i) as u8 | 0x40)
                .collect();
            let mut chunk = chunk;
            chunk[100] = b'\n';
            input.extend(&chunk);
            log.push(&chunk);
        }
        let (head, tail) = log.bytes.as_slices();
        assert!(!head.is_empty() && !tail.is_empty());
        (log, input)
    }

    #[test]
    fn x5639d_copies_out_of_the_ring_by_slice() {
        use crate::input::tests::ALLOCATOR;
        use stats_alloc::Region;
        let (log, input) = full_wrapped_log();
        let (start, end) = (log.start(), log.end());
        let across = log.bytes.as_slices().0.len() as u64 + start;
        let region = Region::new(ALLOCATOR);
        let sliced = log.slice(across - 5, across + 5);
        let raw = log.raw(start).unwrap();
        let from = log.from(start).unwrap();
        let used = region.change().allocations;
        assert_eq!(
            &*sliced,
            &input[(across - 5) as usize..(across + 5) as usize]
        );
        assert_eq!(raw, input[start as usize..end as usize]);
        assert_eq!(from.bytes, raw);
        assert_eq!(&*log.slice(end - 3, end + 9), &input[(end - 3) as usize..]);
        assert!(log.raw(end).unwrap().is_empty());
        assert!(
            used <= 2 + 1 + 1 + checkpoint_allocations(&log),
            "copies took {used} allocations"
        );
    }

    fn checkpoint_allocations(log: &Log) -> usize {
        use crate::input::tests::ALLOCATOR;
        use stats_alloc::Region;
        let region = Region::new(ALLOCATOR);
        drop(log.checkpoint.clone());
        region.change().allocations
    }

    #[test]
    fn x5639d_absorbing_evicted_output_allocates_nothing() {
        use crate::input::tests::ALLOCATOR;
        use stats_alloc::Region;
        let line = b"\x1b[32mline\x1b[0m some output text here with words\r\n";
        let chunk: Vec<u8> = line.iter().copied().cycle().take(8192).collect();
        let mut log = Log::default();
        for _ in 0..140 {
            log.push(&chunk);
        }
        let region = Region::new(ALLOCATOR);
        log.push(&chunk);
        assert_eq!(region.change().allocations, 0);
    }
}
