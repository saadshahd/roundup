use super::*;

pub(super) struct ScreenState {
    pub(super) parser: ScreenParser,
    pub(super) after: u64,
    pub(super) log: Arc<Mutex<output::Log>>,
    pub(super) cursors: std::collections::HashMap<String, u64>,
    pub(super) snapshot_available: bool,
    pub(super) scrollback_rows: usize,
    pub(super) cols: u16,
    pub(super) rows: u16,
    pub(super) scheme_notices: bool,
    pub(super) status: status::Mirror,
    pub(super) unpublished: pictures::Unpublished,
    pub(super) printed: Arc<AtomicBool>,
    #[cfg(feature = "ghostty-vt")]
    pub(super) views: view::Views,
}

#[cfg(feature = "ghostty-vt")]
pub(super) type ScreenEngine = screen_ghostty::GhosttyScreen;

#[cfg(not(feature = "ghostty-vt"))]
pub(super) struct ScreenEngine(vt100::Parser<Seen>);

#[cfg(not(feature = "ghostty-vt"))]
impl ScreenEngine {
    pub(super) fn new(rows: u16, cols: u16, scrollback: usize) -> Result<Self, Error> {
        Ok(Self(vt100::Parser::new_with_callbacks(
            rows,
            cols,
            scrollback,
            Seen::default(),
        )))
    }

    pub(super) fn size(&self) -> (u16, u16) {
        self.0.screen().size()
    }

    pub(super) fn feed_seen(&mut self, data: &[u8]) -> Seen {
        self.0.process(data);
        std::mem::take(self.0.callbacks_mut())
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16, keep: usize) {
        self.0.screen_mut().set_size(rows, cols);
        self.0.screen_mut().set_scrollback_len(keep);
    }

    pub(super) fn visible_rows(&self) -> Vec<String> {
        let (_, cols) = self.0.screen().size();
        self.0.screen().rows(0, cols).collect()
    }

    #[cfg(test)]
    pub(super) fn contents(&self) -> String {
        self.0.screen().contents()
    }

    pub(super) fn formatted_snapshot(&self) -> Result<Vec<u8>, Error> {
        formatted_snapshot(&self.0)
    }
}

pub(super) enum ScreenParser {
    Pending,
    Active(Box<ScreenEngine>),
    Failed,
}

impl ScreenState {
    pub(super) fn new(cols: u16, rows: u16) -> Self {
        let snapshot_available = snapshot_size_supported(cols, rows);
        let scrollback_rows = if snapshot_available {
            SNAPSHOT_SCROLLBACK.min(SNAPSHOT_MAX_HISTORY_CELLS / usize::from(cols))
        } else {
            0
        };
        Self {
            parser: ScreenParser::Pending,
            after: 0,
            log: Arc::default(),
            cursors: Default::default(),
            snapshot_available,
            scrollback_rows,
            cols,
            rows,
            unpublished: Arc::default(),
            printed: Arc::default(),
            scheme_notices: false,
            status: Default::default(),
            #[cfg(feature = "ghostty-vt")]
            views: Default::default(),
        }
    }

    pub(super) fn resize(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows = rows;
        if self.snapshot_available && snapshot_size_supported(cols, rows) {
            let keep = SNAPSHOT_SCROLLBACK.min(SNAPSHOT_MAX_HISTORY_CELLS / usize::from(cols));
            self.scrollback_rows = keep;
            if let ScreenParser::Active(parser) = &mut self.parser {
                parser.resize(rows, cols, keep);
            }
        } else {
            self.snapshot_available = false;
        }
        #[cfg(feature = "ghostty-vt")]
        self.views.resized.send_replace(());
    }

    #[cfg(feature = "ghostty-vt")]
    pub(super) fn pass_copies(&self, seen: &Seen) {
        self.views.pass_copies(&seen.copies);
    }

    #[cfg(not(feature = "ghostty-vt"))]
    pub(super) fn pass_copies(&self, _: &Seen) {}

    #[cfg(feature = "ghostty-vt")]
    pub(super) fn picture_files(&self) -> Vec<std::path::PathBuf> {
        match &self.parser {
            ScreenParser::Active(parser) => parser.picture_files(),
            ScreenParser::Pending | ScreenParser::Failed => Vec::new(),
        }
    }

    #[cfg(not(feature = "ghostty-vt"))]
    pub(super) fn picture_files(&self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }

    pub(super) fn ensure_parser(&mut self) -> Option<&mut ScreenEngine> {
        if matches!(&self.parser, ScreenParser::Pending) {
            let (rows, cols, scrollback) = if self.snapshot_available {
                (self.rows, self.cols, self.scrollback_rows)
            } else {
                (TITLE_ROWS, TITLE_COLS, 0)
            };
            match ScreenEngine::new(rows, cols, scrollback) {
                Ok(engine) => self.parser = ScreenParser::Active(Box::new(engine)),
                Err(err) => {
                    log::error!("terminal screen parser failed to initialize: {err}");
                    self.parser = ScreenParser::Failed;
                }
            }
        }
        match &mut self.parser {
            ScreenParser::Active(parser) => Some(parser),
            ScreenParser::Pending | ScreenParser::Failed => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Seen {
    pub(super) titles: Vec<String>,
    pub(super) requests: Vec<scheme::Request>,
    #[cfg(feature = "ghostty-vt")]
    pub(super) replies: Vec<u8>,
    #[cfg(feature = "ghostty-vt")]
    pub(super) copies: Vec<Vec<u8>>,
}

#[cfg(not(feature = "ghostty-vt"))]
impl vt100::Callbacks for Seen {
    fn set_window_title(&mut self, _: &mut vt100::Screen, title: &[u8]) {
        self.titles
            .push(String::from_utf8_lossy(title).into_owned());
    }

    fn unhandled_csi(
        &mut self,
        _: &mut vt100::Screen,
        first: Option<u8>,
        second: Option<u8>,
        params: &[&[u16]],
        last: char,
    ) {
        self.requests
            .extend(scheme::from_csi(first, second, params, last));
    }

    fn unhandled_osc(&mut self, _: &mut vt100::Screen, params: &[&[u8]]) {
        if let [b"0" | b"2", pieces @ ..] = params {
            self.titles
                .push(String::from_utf8_lossy(&pieces.join(&b';')).into_owned());
        }
        self.requests.extend(scheme::from_osc(params));
    }
}

#[cfg(not(feature = "ghostty-vt"))]
pub(super) fn formatted_snapshot<CB: vt100::Callbacks>(
    parser: &vt100::Parser<CB>,
) -> Result<Vec<u8>, Error> {
    let screen = parser.screen();
    let mut visible = screen.state_formatted_with_last_char();
    visible.extend(parser.pending_formatted());
    let alternate = screen.alternate_screen();
    let alt_enter = if alternate {
        b"\x1b[?47h".as_slice()
    } else {
        &[]
    };
    if alt_enter.len() + visible.len() > SNAPSHOT_MAX_BYTES {
        return Err(Error::conflict(
            "terminal visible screen exceeds snapshot limit",
        ));
    }

    let (rows, _) = screen.size();
    let normal = if alternate {
        let state = screen.normal_state_formatted();
        if state.len() + alt_enter.len() + visible.len() <= SNAPSHOT_MAX_BYTES {
            state
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let mut history: std::collections::VecDeque<Vec<u8>> = if !alternate || !normal.is_empty() {
        screen
            .scrollback_rows_formatted()
            .map(|mut line| {
                line.extend_from_slice(b"\r\n");
                line
            })
            .collect()
    } else {
        std::collections::VecDeque::new()
    };
    while history.len() > SNAPSHOT_SCROLLBACK {
        history.pop_front();
    }

    let flush_len = usize::from(rows.saturating_sub(1));
    let mut history_bytes: usize = history.iter().map(Vec::len).sum();
    let base = normal.len() + alt_enter.len() + visible.len();
    while !history.is_empty() && base + history_bytes + flush_len > SNAPSHOT_MAX_BYTES {
        if let Some(dropped) = history.pop_front() {
            history_bytes -= dropped.len();
        }
    }
    let flush = if history.is_empty() { 0 } else { flush_len };

    let total = base + history_bytes + flush;
    let mut data = Vec::with_capacity(total);
    for line in history {
        data.extend_from_slice(&line);
    }
    data.resize(data.len() + flush, b'\n');
    data.extend_from_slice(&normal);
    data.extend_from_slice(alt_enter);
    data.extend_from_slice(&visible);
    Ok(data)
}

pub(super) fn snapshot_size_supported(cols: u16, rows: u16) -> bool {
    u32::from(cols) * u32::from(rows) <= SNAPSHOT_MAX_CELLS
}

impl Terminals {
    pub fn catch_up(
        &self,
        params: &contracts::terminal::CatchUpParams,
    ) -> Result<contracts::terminal::CatchUp, RpcError> {
        Ok(self.catch_up_in(params)?)
    }

    fn catch_up_in(
        &self,
        params: &contracts::terminal::CatchUpParams,
    ) -> Result<contracts::terminal::CatchUp, Error> {
        use contracts::terminal::CatchUp;
        let number = parse_terminal_number(&params.id)?;
        let table = self.shared.table()?;
        let entry = table
            .get(&number)
            .ok_or_else(|| Error::not_found(format!("terminal {}", params.id)))?;
        if entry.info.incarnation != params.incarnation {
            return Err(Error::conflict(
                "original Terminal is no longer available in this Project",
            ));
        }
        let log = Arc::clone(&entry.screen.locked("terminal screen lock")?.log);
        let id = entry.info.id.clone();
        let incarnation = entry.info.incarnation.clone();
        drop(table);
        let log = log.locked("terminal log lock")?;
        let data = log.raw(params.after)?;
        let after = log.end();
        if params.after < log.start() {
            return Ok(CatchUp::Gap {
                id,
                incarnation,
                from: log.start(),
                after,
            });
        }
        Ok(CatchUp::Contiguous {
            id,
            incarnation,
            from: params.after,
            after,
            data: STANDARD.encode(data),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::terminal::{CatchUp, CatchUpParams};

    fn session() -> Vec<Vec<u8>> {
        let mut seed = 0x8932_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u8
        };
        let mut chunks = Vec::new();
        for line in 0..40 {
            let word: String = (0..8).map(|_| char::from(b'a' + next() % 26)).collect();
            chunks.push(format!("\x1b[3{}m{line} {word}\x1b[0m\r\n", next() % 8).into_bytes());
        }
        chunks.push(b"\x1b[2;5H\x1b[1;4;32mmoved\x1b[0m\x1b[K".to_vec());
        chunks.push(b"\x1b[8;30;100t".to_vec());
        chunks.push(b"\x1b[?1049h\x1b[2J\x1b[Halternate \xe2\x9c\x93\x1b[?1049l".to_vec());
        chunks.push((0..64).map(|_| next()).collect());
        chunks
    }

    #[test]
    fn tl8932e_catch_up_matches_the_recorded_reply() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), rpc::Bus::new()).unwrap();
        let id = terminals.open_read_only("8932", 80, 24).unwrap();
        for chunk in session() {
            terminals.append(&id, &chunk).unwrap();
        }
        let incarnation = futures_lite_block(terminals.list()).remove(0).incarnation;
        let reply = terminals
            .catch_up(&CatchUpParams {
                id,
                incarnation,
                after: 0,
            })
            .unwrap();
        let CatchUp::Contiguous {
            from, after, data, ..
        } = reply
        else {
            panic!("a gap")
        };
        let recorded: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/tl8932e_reply.json")).unwrap();
        assert_eq!(
            serde_json::json!({"from": from, "after": after, "data": data}),
            recorded
        );
    }

    fn futures_lite_block<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(future)
    }

    #[cfg(not(feature = "ghostty-vt"))]
    fn assert_cell_eq(
        context: &str,
        row: usize,
        col: u16,
        actual: &vt100::Cell,
        expected: &vt100::Cell,
    ) {
        assert_eq!(
            (
                actual.contents(),
                actual.fgcolor(),
                actual.bgcolor(),
                actual.bold(),
                actual.dim(),
                actual.italic(),
                actual.underline(),
                actual.inverse(),
                actual.is_wide(),
                actual.is_wide_continuation(),
            ),
            (
                expected.contents(),
                expected.fgcolor(),
                expected.bgcolor(),
                expected.bold(),
                expected.dim(),
                expected.italic(),
                expected.underline(),
                expected.inverse(),
                expected.is_wide(),
                expected.is_wide_continuation(),
            ),
            "{context} cell ({row}, {col})",
        );
    }

    #[cfg(not(feature = "ghostty-vt"))]
    fn assert_rows_eq(context: &str, actual: &vt100::Screen, expected: &vt100::Screen) {
        let (rows, cols) = expected.size();
        assert_eq!(actual.size(), (rows, cols), "{context} size");
        for row in 0..rows {
            for col in 0..cols {
                assert_cell_eq(
                    context,
                    usize::from(row),
                    col,
                    actual.cell(row, col).unwrap(),
                    expected.cell(row, col).unwrap(),
                );
            }
        }
    }

    #[cfg(not(feature = "ghostty-vt"))]
    fn assert_snapshot_state_eq(
        context: &str,
        actual: &vt100::Parser,
        expected: &vt100::Parser,
        snapshot_len: usize,
    ) {
        let a = actual.screen();
        let e = expected.screen();
        assert_eq!(
            (
                a.alternate_screen(),
                a.application_cursor(),
                a.application_keypad(),
                a.bracketed_paste(),
                a.mouse_protocol_mode(),
                a.mouse_protocol_encoding(),
                a.hide_cursor(),
                a.cursor_position(),
            ),
            (
                e.alternate_screen(),
                e.application_cursor(),
                e.application_keypad(),
                e.bracketed_paste(),
                e.mouse_protocol_mode(),
                e.mouse_protocol_encoding(),
                e.hide_cursor(),
                e.cursor_position(),
            ),
            "{context} modes and cursor",
        );
        assert_rows_eq(&format!("{context} visible"), a, e);

        let mut actual_normal = actual.clone();
        let mut expected_normal = expected.clone();
        if e.alternate_screen() {
            actual_normal.process(b"\x1b[?47l");
            expected_normal.process(b"\x1b[?47l");
            assert_rows_eq(
                &format!("{context} normal-under-alt"),
                actual_normal.screen(),
                expected_normal.screen(),
            );
        }

        let mut a_hist = actual_normal.screen().clone();
        let mut e_hist = expected_normal.screen().clone();
        a_hist.set_scrollback(usize::MAX);
        e_hist.set_scrollback(usize::MAX);
        let a_count = a_hist.scrollback();
        let e_count = e_hist.scrollback();
        assert!(
            a_count <= e_count,
            "{context} history count {a_count} exceeded reference {e_count}",
        );
        if snapshot_len < SNAPSHOT_MAX_BYTES {
            assert_eq!(
                a_count, e_count,
                "{context} history count lost rows below 1 MB budget",
            );
        }
        let (_, cols) = e_hist.size();
        for offset in 1..=a_count {
            a_hist.set_scrollback(offset);
            e_hist.set_scrollback(offset);
            for col in 0..cols {
                assert_cell_eq(
                    &format!("{context} history-{offset}"),
                    offset,
                    col,
                    a_hist.cell(0, col).unwrap(),
                    e_hist.cell(0, col).unwrap(),
                );
            }
        }
    }

    #[cfg(not(feature = "ghostty-vt"))]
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

    #[cfg(not(feature = "ghostty-vt"))]
    #[test]
    fn x9270b_snapshot_cut_inside_a_sequence_loses_no_byte() {
        let (rows, cols) = (6, 40);
        let stream = "\x1b[?1049h\x1b]0;title\x07\x1b[2;1H\u{250c}\u{2500}\u{2500}\u{252c}\u{2500}\u{2510}\x1b[1B\x1b[1G\u{2502} A\x1b[4G\u{2502}\x1b[38;2;200;120;40mB\x1b[0m\x1b[6G\u{2502}\x1b[3;1H\u{2514}\u{2500}\u{2500}\u{2534}\u{2500}\u{2518}";
        let input = stream.as_bytes();
        let mut reference = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
        reference.process(input);
        for cut in 0..=input.len() {
            let mut prefix = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            prefix.process(&input[..cut]);
            let mut restored = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            restored.process(&formatted_snapshot(&prefix).unwrap());
            restored.process(&input[cut..]);
            assert_rows_eq(&format!("cut={cut}"), restored.screen(), reference.screen());
        }
    }

    #[cfg(not(feature = "ghostty-vt"))]
    #[test]
    fn x9270c_snapshot_keeps_repeated_box_lines() {
        let (rows, cols) = (5, 40);
        let stream = "\x1b[?1049h\x1b[1H  \u{250c}\u{2500}\x1b[8b\u{252c}\u{2500}\x1b[10b\u{2510}\x1b[2H  \u{2502}\x1b[6GFile\x1b[13G\u{2502}\x1b[18GFix\x1b[26G\u{2502}\x1b[3H  \u{251c}\u{2500}\x1b[8b\u{253c}\u{2500}\x1b[10b\u{2524}\x1b[4H  \u{2514}\u{2500}\x1b[8b\u{2534}\u{2500}\x1b[10b\u{2518}\x1b[5H\x1b[3`x";
        let mut live = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
        live.process(stream.as_bytes());
        let mut restored = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
        restored.process(&formatted_snapshot(&live).unwrap());
        let line = |l: char, m: char, r: char| {
            format!(
                "  {l}{}{m}{}{r}",
                "\u{2500}".repeat(9),
                "\u{2500}".repeat(11)
            )
        };
        assert_eq!(
            restored.screen().rows(0, cols).collect::<Vec<_>>(),
            [
                line('\u{250c}', '\u{252c}', '\u{2510}'),
                "  \u{2502}  File   \u{2502}    Fix     \u{2502}".to_owned(),
                line('\u{251c}', '\u{253c}', '\u{2524}'),
                line('\u{2514}', '\u{2534}', '\u{2518}'),
                "  x".to_owned(),
            ]
        );
    }

    #[cfg(not(feature = "ghostty-vt"))]
    #[test]
    fn x9270d_rep_after_snapshot_repeats_the_cut_character() {
        let (rows, cols) = (3, 40);
        for prefix in ["", "\x1b[3Hx\x1b[1H"] {
            let mut live = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            live.process(format!("{prefix}\u{251c}\u{2500}").as_bytes());
            let mut restored = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            restored.process(&formatted_snapshot(&live).unwrap());
            let tail = "\x1b[22b\u{253c}".as_bytes();
            live.process(tail);
            restored.process(tail);
            let want = format!("\u{251c}{}\u{253c}", "\u{2500}".repeat(23));
            assert_eq!(live.screen().rows(0, cols).next().unwrap(), want);
            assert_eq!(restored.screen().rows(0, cols).next().unwrap(), want);
        }
    }

    #[cfg(not(feature = "ghostty-vt"))]
    #[test]
    fn x9270_formatted_snapshot_matches_live_stream_at_every_chunk_boundary() {
        let (rows, cols) = (8, 48);
        for seed in [0x9270_u32, 0x51a7_u32] {
            let chunks = x9270_stream(seed);
            let mut reference = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            for chunk in &chunks {
                reference.process(chunk);
            }

            let mut prefix = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
            for k in 0..=chunks.len() {
                if k > 0 {
                    prefix.process(&chunks[k - 1]);
                }
                let snapshot = formatted_snapshot(&prefix).unwrap();
                assert!(snapshot.len() <= SNAPSHOT_MAX_BYTES);

                let mut restored = vt100::Parser::new(rows, cols, SNAPSHOT_SCROLLBACK);
                restored.process(&snapshot);
                assert_snapshot_state_eq(
                    &format!("seed={seed:#x} cut={k} at-cut"),
                    &restored,
                    &prefix,
                    snapshot.len(),
                );

                for tail in &chunks[k..] {
                    restored.process(tail);
                }
                assert_snapshot_state_eq(
                    &format!("seed={seed:#x} cut={k} final"),
                    &restored,
                    &reference,
                    snapshot.len(),
                );
            }
        }
    }
}
