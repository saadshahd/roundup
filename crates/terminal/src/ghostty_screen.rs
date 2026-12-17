use super::*;
use ghostty_vt::{
    ColorScheme, EXTRAS_ALL, Effects, Format, Formatter, Mode, PointCoord, PointTag, RenderState,
    Rgb, Terminal, Wide,
};

#[derive(Default)]
struct Pending {
    titles: Vec<String>,
    replies: Vec<Vec<u8>>,
}

pub(super) struct Engine {
    terminal: Terminal,
    pending: Arc<Mutex<Pending>>,
    notices: bool,
}

impl Engine {
    pub(super) fn new(rows: u16, cols: u16, scrollback: usize) -> Option<Self> {
        let mut terminal = Terminal::new(cols, rows, Some(scrollback)).ok()?;
        let pending = Arc::new(Mutex::new(Pending::default()));
        let replies = Arc::clone(&pending);
        let titles = Arc::clone(&pending);
        let effects = Effects {
            write_pty: Some(Box::new(move |bytes| {
                if let Ok(mut pending) = replies.lock() {
                    pending.replies.push(bytes.to_vec());
                }
            })),
            title_changed: Some(Box::new(move |title| {
                if let Ok(mut pending) = titles.lock() {
                    pending.titles.push(title.to_owned());
                }
            })),
            color_scheme: Some(Box::new(|| Some(ColorScheme::Dark))),
            ..Effects::default()
        };
        terminal.set_effects(effects, 0).ok()?;
        let grey = Rgb {
            r: 128,
            g: 128,
            b: 128,
        };
        terminal
            .set_default_colors(grey, grey, grey, &PALETTE)
            .ok()?;
        Some(Self {
            terminal,
            pending,
            notices: false,
        })
    }

    pub(super) fn process(&mut self, data: &[u8]) -> Seen {
        self.terminal.vt_write(data);
        let mut seen = Seen::default();
        if let Ok(mut pending) = self.pending.lock() {
            seen.titles = std::mem::take(&mut pending.titles);
            seen.requests = std::mem::take(&mut pending.replies)
                .iter()
                .filter_map(|reply| request_of(reply))
                .collect();
        }
        let notices = self.terminal.mode(Mode::ReportColorScheme).unwrap_or(false);
        if notices != self.notices {
            self.notices = notices;
            seen.requests.push(scheme::Request::Notices(notices));
        }
        seen
    }

    pub(super) fn size(&self) -> (u16, u16) {
        (
            self.terminal.rows().unwrap_or(0),
            self.terminal.cols().unwrap_or(0),
        )
    }

    pub(super) fn rows(&self) -> Vec<String> {
        let mut rows = Vec::new();
        let Ok(mut render) = RenderState::new() else {
            return rows;
        };
        if render.update(&self.terminal).is_err() {
            return rows;
        }
        let _ = render.visit_rows(|_, cells| {
            let mut line = String::new();
            cells.for_each_cell(|cell| match cell.wide {
                Wide::SpacerTail | Wide::SpacerHead => {}
                _ if cell.text.is_empty() => line.push(' '),
                _ => line.push_str(cell.text),
            });
            line.truncate(line.trim_end().len());
            rows.push(line);
        });
        rows
    }

    #[cfg(test)]
    pub(super) fn contents(&self) -> String {
        let mut rows = self.rows();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        rows.join("\n")
    }

    pub(super) fn resize(&mut self, rows: u16, cols: u16, scrollback: usize) {
        let _ = self.terminal.set_scrollback_lines(scrollback);
        let _ = self.terminal.resize(cols, rows, 1, 1);
    }

    pub(super) fn snapshot(&self) -> Result<Vec<u8>, Error> {
        let (rows, cols) = self.size();
        let corner = |x: u16, y: u32| PointCoord { x, y };
        let visible = self
            .terminal
            .select_range(
                PointTag::Viewport,
                corner(0, 0),
                PointTag::Viewport,
                corner(cols.saturating_sub(1), u32::from(rows.saturating_sub(1))),
                false,
            )
            .map_err(|err| Error::internal(format!("screen formatter: {err:?}")))?;
        let mut formatter = Formatter::new(&self.terminal)
            .map_err(|err| Error::internal(format!("screen formatter: {err:?}")))?;
        formatter
            .set_format(Format::Vt)
            .and_then(|()| formatter.set_extras(EXTRAS_ALL))
            .and_then(|()| formatter.set_selection(Some(&visible)))
            .map_err(|err| Error::internal(format!("screen formatter: {err:?}")))?;
        let data = formatter
            .format()
            .map_err(|err| Error::internal(format!("screen formatter: {err:?}")))?;
        if data.len() > SNAPSHOT_MAX_BYTES {
            return Err(Error::conflict(
                "terminal visible screen exceeds snapshot limit",
            ));
        }
        Ok(data)
    }
}

const PALETTE: [Rgb; 16] = {
    const fn c(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }
    [
        c(0x1d, 0x1f, 0x21),
        c(0xcc, 0x66, 0x66),
        c(0xb5, 0xbd, 0x68),
        c(0xf0, 0xc6, 0x74),
        c(0x81, 0xa2, 0xbe),
        c(0xb2, 0x94, 0xbb),
        c(0x8a, 0xbe, 0xb7),
        c(0xc5, 0xc8, 0xc6),
        c(0x66, 0x66, 0x66),
        c(0xd5, 0x4e, 0x53),
        c(0xb9, 0xca, 0x4a),
        c(0xe7, 0xc5, 0x47),
        c(0x7a, 0xa6, 0xda),
        c(0xc3, 0x97, 0xd8),
        c(0x70, 0xc0, 0xb1),
        c(0xea, 0xea, 0xea),
    ]
};

fn request_of(reply: &[u8]) -> Option<scheme::Request> {
    use scheme::{Query, Request::Ask};
    if reply.starts_with(b"\x1b]10;") {
        Some(Ask(Query::Foreground))
    } else if reply.starts_with(b"\x1b]11;") {
        Some(Ask(Query::Background))
    } else if reply.starts_with(b"\x1b[?997;") {
        Some(Ask(Query::Scheme))
    } else if reply.starts_with(b"\x1b[?") && reply.ends_with(b"c") {
        Some(Ask(Query::DeviceAttributes))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scheme::{Query, Request};

    fn plain(engine: &Engine) -> String {
        let mut formatter = Formatter::new(&engine.terminal).unwrap();
        formatter.set_format(Format::Plain).unwrap();
        String::from_utf8(formatter.format().unwrap()).unwrap()
    }

    fn stream() -> Vec<Vec<u8>> {
        let mut chunks = Vec::new();
        for i in 0..24u8 {
            chunks.push(
                format!(
                    "\x1b[1;38;2;{};{};40;48;5;{}mline-{i:02} 漢字 👨‍👩‍👧\x1b[0m plain \x1b[3;4:3mx\x1b[0m\r\n",
                    i * 9,
                    255 - i * 9,
                    i + 16
                )
                .into_bytes(),
            );
        }
        chunks.push(b"\x1b[2;5H\x1b[7mmoved\x1b[0m\x1b[K\x1b[?2004h".to_vec());
        chunks.push(b"\x1b[?1049h\x1b[2J\x1b[H\x1b[?25lalt \xe2\x9c\x93".to_vec());
        chunks.push(b"\x1b[?1049l\x1b[0m back\r\nlast".to_vec());
        chunks
    }

    fn modes(engine: &Engine) -> Vec<bool> {
        [
            Mode::AltScreenSaveCursorClearEnter,
            Mode::BracketedPaste,
            Mode::CursorVisible,
            Mode::Wraparound,
        ]
        .iter()
        .map(|mode| engine.terminal.mode(*mode).unwrap())
        .collect()
    }

    #[test]
    fn gt1_a_snapshot_restores_the_screen_at_every_chunk_boundary() {
        let chunks = stream();
        let mut reference = Engine::new(8, 40, 1000).unwrap();
        chunks.iter().for_each(|chunk| {
            reference.process(chunk);
        });
        let mut prefix = Engine::new(8, 40, 1000).unwrap();
        for cut in 0..=chunks.len() {
            if let Some(chunk) = cut.checked_sub(1).and_then(|at| chunks.get(at)) {
                prefix.process(chunk);
            }
            let snapshot = prefix.snapshot().unwrap();
            let mut restored = Engine::new(8, 40, 1000).unwrap();
            restored.process(&snapshot);
            assert_eq!(restored.size(), prefix.size(), "cut {cut} size");
            assert_eq!(restored.rows(), prefix.rows(), "cut {cut} rows");
            assert_eq!(modes(&restored), modes(&prefix), "cut {cut} modes");
            assert_eq!(
                restored.terminal.cursor().unwrap(),
                prefix.terminal.cursor().unwrap(),
                "cut {cut} cursor"
            );
            assert_eq!(restored.snapshot().unwrap(), snapshot, "cut {cut} cells");
            if prefix
                .terminal
                .mode(Mode::AltScreenSaveCursorClearEnter)
                .unwrap()
            {
                continue;
            }
            for tail in chunks.iter().skip(cut) {
                restored.process(tail);
            }
            assert_eq!(restored.rows(), reference.rows(), "cut {cut} final rows");
            assert_eq!(
                restored.snapshot().unwrap(),
                reference.snapshot().unwrap(),
                "cut {cut} final cells"
            );
        }
    }

    #[test]
    fn gt1_the_screen_keeps_wide_graphemes_and_bounded_scrollback() {
        let mut engine = Engine::new(3, 10, 5).unwrap();
        for line in 0..5000 {
            engine.process(format!("{:02}漢👨‍👩‍👧\r\n", line % 100).as_bytes());
        }
        assert_eq!(engine.rows()[1], "99漢👨‍👩‍👧");
        let history = plain(&engine);
        assert!(history.lines().count() < 5000, "scrollback is unbounded");
        engine.resize(3, 4, 5);
        assert_eq!(engine.size(), (3, 4));
    }

    #[test]
    fn gt1_queries_reach_the_daemon_as_requests_and_nothing_else() {
        let mut engine = Engine::new(24, 80, 0).unwrap();
        let seen = engine
            .process(b"\x1b]0;one\x07\x1b[c\x1b]10;?\x07\x1b]11;?\x1b\\\x1b[?996n\x1b[6n\x1b[>q");
        assert_eq!(seen.titles, ["one"]);
        assert_eq!(
            seen.requests,
            [
                Request::Ask(Query::DeviceAttributes),
                Request::Ask(Query::Foreground),
                Request::Ask(Query::Background),
                Request::Ask(Query::Scheme),
            ]
        );
        assert_eq!(
            engine.process(b"\x1b[?2031h").requests,
            [Request::Notices(true)]
        );
        assert_eq!(
            engine.process(b"\x1b[?2031l").requests,
            [Request::Notices(false)]
        );
    }
}
