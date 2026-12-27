use std::time::Duration;

use contracts::terminal::{Scheme, SchemeParams, TextPlace, Turn};
use fastrand::Rng;
use ghostty_vt::{
    Mode, PointCoord, PointTag, RenderState, Rgb, Screen, Style, Terminal, TrackedGridRef, Wide,
};
use terminal::{Output, Terminals, ViewStream};
use tokio::time::Instant;

use crate::common::{PATIENCE, open, sh, until_printed};

mod engine;
mod pictures;

const FG: Rgb = Rgb::new(0xf5, 0xf5, 0xf7);
const BG: Rgb = Rgb::new(0x1c, 0x1c, 0x1e);
const QUIET: Duration = Duration::from_secs(3);

const MODES: [Mode; 15] = [
    Mode::CursorKeys,
    Mode::ReverseColors,
    Mode::KeypadKeys,
    Mode::BackarrowKeyMode,
    Mode::FocusEvent,
    Mode::MouseAlternateScroll,
    Mode::BracketedPaste,
    Mode::MouseEventAny,
    Mode::MouseEventButton,
    Mode::MouseEventNormal,
    Mode::MouseEventX10,
    Mode::MouseFormatSgrPixels,
    Mode::MouseFormatSgr,
    Mode::MouseFormatUrxvt,
    Mode::MouseFormatUtf8,
];

fn engine(cols: u16, rows: u16) -> Terminal {
    let mut terminal = Terminal::new(cols, rows, None).unwrap();
    terminal.set_scrollback_bytes(64 << 20).unwrap();
    terminal.set_scrollback_lines(10_000).unwrap();
    terminal.set_default_colors(FG, BG, FG, &[FG; 16]).unwrap();
    terminal
}

#[derive(Debug, PartialEq)]
struct Cell {
    text: String,
    style: Style,
    wide: Wide,
    link: Option<String>,
}

#[derive(Debug, PartialEq)]
struct Shown {
    cells: Vec<Vec<Cell>>,
    wraps: Vec<bool>,
    cursor: Option<(u16, u16, bool)>,
    shape: String,
    modes: Vec<Mode>,
    keys: (u8, bool),
    colors: ghostty_vt::ColorOverrides,
}

fn strongest(on: Vec<Mode>) -> Vec<Mode> {
    let weaker = |modes: &[Mode]| {
        on.iter()
            .filter(|mode| modes.contains(mode))
            .skip(1)
            .copied()
            .collect::<Vec<_>>()
    };
    let hidden = [weaker(&MODES[7..11]), weaker(&MODES[11..])].concat();
    on.into_iter()
        .filter(|mode| !hidden.contains(mode))
        .collect()
}

fn shown(terminal: &Terminal) -> Shown {
    let mut state = RenderState::new().unwrap();
    state.update(terminal).unwrap();
    let (cols, rows) = (terminal.cols().unwrap(), terminal.rows().unwrap());
    let wrapped = |y: u16| terminal.row_wrapped(PointTag::Viewport, y.into()).unwrap();
    let mut cells = Vec::new();
    state
        .visit_rows(|meta, row| {
            let y = u16::try_from(meta.viewport_y).unwrap();
            let mut line = Vec::new();
            row.for_each_cell(|cell| {
                let x = line.len() as u16;
                let seam = x == 0 && y > 0 && wrapped(y - 1)
                    || x + 1 == cols && y + 1 < rows && wrapped(y);
                let link = cell.has_hyperlink().then(|| {
                    let at = PointCoord { x, y: y.into() };
                    terminal.hyperlink_at(PointTag::Viewport, at).unwrap()
                });
                let style = Style {
                    bg: cell.fill().or(cell.style.bg),
                    ..cell.style
                };
                let plain = Style {
                    bg: style.bg,
                    ..Style::default()
                };
                let painted = seam || link.is_some() || style != plain;
                let blank = cell.text.is_empty() || painted && cell.text == " ";
                line.push(Cell {
                    text: if blank { "" } else { cell.text }.to_owned(),
                    style,
                    wide: match cell.wide {
                        Wide::SpacerHead => Wide::Narrow,
                        wide => wide,
                    },
                    link: link.flatten(),
                });
            });
            cells.push(line);
        })
        .unwrap();
    let cursor = state.cursor().unwrap();
    let on = |mode: &Mode| terminal.mode(*mode).unwrap();
    Shown {
        cells,
        wraps: (0..rows - 1).map(wrapped).collect(),
        cursor: cursor.map(|at| (at.x, at.y, at.visible)),
        shape: cursor.map_or_else(String::new, |at| format!("{:?} {}", at.style, at.blinking)),
        modes: strongest(MODES.into_iter().filter(on).collect()),
        keys: (
            terminal.kitty_keyboard_flags().unwrap(),
            terminal.modify_other_keys().unwrap(),
        ),
        colors: terminal.color_overrides().unwrap(),
    }
}

struct Header {
    size: (u16, u16),
    first: u64,
    top: u64,
    end: u64,
    alternate: bool,
    joined: bool,
    turns: u64,
}

fn header(frame: &[u8]) -> Header {
    let text = String::from_utf8_lossy(frame);
    let rest = text.strip_prefix("\x1b[?2026h\x1b]7502;").unwrap();
    assert!(text.ends_with("\x1b[?2026l"));
    let fields: Vec<u64> = rest
        .split('\x07')
        .next()
        .unwrap()
        .split(';')
        .map(|field| field.parse().unwrap())
        .collect();
    Header {
        size: (fields[0] as u16, fields[1] as u16),
        first: fields[2],
        top: fields[3],
        end: fields[4],
        alternate: fields[5] == 1,
        joined: fields[6] == 1,
        turns: fields[7],
    }
}

fn painted(frame: &[u8]) -> Vec<u8> {
    let frame = std::str::from_utf8(frame).unwrap();
    let mut parts = frame.split("\x1b]7504;");
    let mut plain = parts.next().unwrap().to_owned();
    for part in parts {
        let (cell, rest) = part.split_once('\x07').unwrap();
        let (_, text) = cell.split_once(';').unwrap();
        plain.extend([text, rest]);
    }
    plain.into_bytes()
}

struct Pane {
    view: ViewStream,
    painter: Terminal,
    offset: u64,
}

impl Pane {
    fn new(terminals: &Terminals, id: &str, cols: u16, rows: u16) -> Self {
        Self {
            view: terminals.subscribe_view(id, None).unwrap(),
            painter: engine(cols, rows),
            offset: 0,
        }
    }

    async fn frame(&mut self) -> Option<Vec<u8>> {
        let frame = tokio::time::timeout(QUIET, self.view.next()).await.ok()?;
        let Some(Output::Bytes { offset, bytes }) = frame else {
            panic!("a view sends only bytes")
        };
        assert_eq!(offset, self.offset, "a view has no gap");
        self.offset += bytes.len() as u64;
        let (cols, rows) = header(&bytes).size;
        if (cols, rows) != (self.painter.cols().unwrap(), self.painter.rows().unwrap()) {
            self.painter.resize(cols, rows, 0, 0).unwrap();
        }
        self.painter.vt_write(&painted(&bytes));
        Some(bytes.to_vec())
    }

    async fn settle(&mut self) -> Option<Header> {
        let mut last = None;
        while let Some(frame) = self.frame().await {
            last = Some(header(&frame));
        }
        last
    }
}

fn assert_same(engine: &Terminal, painter: &Terminal, what: &str) {
    let (engine, painter) = (shown(engine), shown(painter));
    for (y, (left, right)) in engine.cells.iter().zip(&painter.cells).enumerate() {
        for (x, (left, right)) in left.iter().zip(right).enumerate() {
            assert_eq!(left, right, "{what}: the cell {x},{y}");
        }
    }
    assert_eq!(engine, painter, "{what}");
}

const TEXTS: [&str; 18] = [
    "a",
    "word ",
    "long words that fill a row ",
    "漢字",
    "한",
    "é",
    "e\u{301}",
    "👩‍👩‍👧",
    "🇳🇱",
    "👍🏽",
    "❤️",
    "\u{10eeee}\u{305}\u{30d}",
    "नि",
    "\t",
    "   ",
    "｡",
    "☰",
    "co\u{ad}op",
];

fn sgr(rng: &mut Rng) -> String {
    let codes = [
        "0",
        "1",
        "2",
        "3",
        "4",
        "4:3",
        "4:4",
        "4:5",
        "21",
        "5",
        "7",
        "8",
        "9",
        "53",
        "22",
        "24",
        "27",
        "31",
        "97",
        "42",
        "103",
        "38;5;200",
        "48;5;17",
        "38;2;1;2;3",
        "48;2;9;8;7",
        "58;5;9",
        "58:2::4:5:6",
        "39",
        "49",
        "59",
    ];
    format!("\x1b[{}m", codes[rng.usize(..codes.len())])
}

fn mode(rng: &mut Rng) -> String {
    let codes = [
        1, 5, 6, 7, 9, 12, 25, 45, 66, 67, 69, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015,
        1016, 1047, 1049, 2004,
    ];
    let code = codes[rng.usize(..codes.len())];
    format!("\x1b[?{code}{}", if rng.bool() { 'h' } else { 'l' })
}

fn token(rng: &mut Rng) -> String {
    let n = rng.u8(1..12);
    let m = rng.u8(1..40);
    match rng.u8(..34) {
        0..=9 => TEXTS[rng.usize(..TEXTS.len())].repeat(rng.usize(1..4)),
        10..=12 => sgr(rng),
        13 | 14 => "\r\n".into(),
        15 => "\n".into(),
        16 | 17 => format!("\x1b[{n};{m}H"),
        18 => format!("\x1b[{n}{}", *rng.choice(b"ABCDEFGZ").unwrap() as char),
        19 => format!(
            "\x1b[{}{}",
            rng.u8(..3),
            *rng.choice(b"JK").unwrap() as char
        ),
        20 => format!("\x1b[{n}{}", *rng.choice(b"LMPX@ST").unwrap() as char),
        21 => format!("\x1b[{};{}r", rng.u8(..8), rng.u8(..12)),
        22 => format!("\x1b[{};{}s", rng.u8(1..8), rng.u8(8..40)),
        23 | 24 => mode(rng),
        25 => [
            "\x1b7", "\x1b8", "\x1bM", "\x1bD", "\x1bE", "\x1b=", "\x1b>",
        ][rng.usize(..7)]
        .into(),
        26 => ["\x1b[3J", "\x1bc", "\x1b[!p", "\x1b#8"][rng.usize(..4)].into(),
        27 => format!("\x1b]8;;https://x.test/{}\x1b\\", rng.u8(..4)),
        28 => "\x1b]8;;\x1b\\".into(),
        29 => format!("\x1b[{} q", rng.u8(..7)),
        30 => format!("\x1b[={};1u", rng.u8(..32)),
        31 => format!("\x1b[>4;{}m", rng.u8(..3)),
        32 => [
            "\x1b]10;#123456\x07",
            "\x1b]11;#010203\x07",
            "\x1b]4;3;#a0b0c0\x07",
            "\x1b]104\x07",
        ][rng.usize(..4)]
        .into(),
        _ => ["\x1b[4h", "\x1b[4l", "\x1b[?2026h", "\x1b[?2026l"][rng.usize(..4)].into(),
    }
}

fn keep_mark(terminal: &Terminal, mark: &mut Option<TrackedGridRef>) {
    if terminal.active_screen().unwrap() == Screen::Primary {
        let row = terminal.scrollback_rows().unwrap().checked_sub(1);
        let at = |y| PointCoord { x: 0, y: y as u32 };
        *mark = row.and_then(|y| terminal.tracked_grid_ref(PointTag::Screen, at(y)).ok());
    }
}

async fn play(seed: u64, steps: usize) {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut rng = Rng::with_seed(seed);
    let (mut cols, mut rows) = (rng.u16(4..30), rng.u16(2..10));
    let id = terminals.open_read_only("oe1", cols, rows).unwrap();
    let mut reference = engine(cols, rows);
    let mut always = Pane::new(&terminals, &id, cols, rows);
    let mut other = Pane::new(&terminals, &id, cols, rows);
    let mut said = Vec::new();
    let mut lost = 0;
    let mut mark = None;
    for step in 0..steps {
        if rng.u8(..12) == 0 {
            (cols, rows) = (rng.u16(4..30), rng.u16(2..10));
            terminals.resize_read_only(&id, cols, rows).unwrap();
            reference.resize(cols, rows, 0, 0).unwrap();
            said.push(format!("<{cols}x{rows}>"));
        } else {
            let tokens: Vec<_> = (0..rng.usize(1..8)).map(|_| token(&mut rng)).collect();
            for token in &tokens {
                keep_mark(&reference, &mut mark);
                reference.vt_write(token.as_bytes());
            }
            let text = tokens.concat();
            let cut = rng.usize(..=text.len());
            for part in [&text.as_bytes()[..cut], &text.as_bytes()[cut..]] {
                terminals.append(&id, part).unwrap();
            }
            said.push(format!("{text:?}"));
        }
        keep_mark(&reference, &mut mark);
        let what = format!(
            "seed {seed}, step {step}, {cols}x{rows}, after {}",
            said[said.len().saturating_sub(12)..].join(" ")
        );
        if let Some(header) = always.settle().await {
            let alternate = reference.active_screen().unwrap() == Screen::Alternate;
            assert_eq!(header.size, (cols, rows), "{what}");
            assert_eq!(header.alternate, alternate, "{what}");
            assert_eq!(header.end, header.top + u64::from(rows), "{what}");
            if !alternate {
                let kept = reference.scrollback_rows().unwrap() as u64;
                assert_eq!(header.top - header.first, kept, "{what}");
            }
            assert!(alternate || header.first >= lost, "{what}");
            lost = if alternate { lost } else { header.first };
        }
        assert_same(&reference, &always.painter, &what);
        if rng.u8(..5) == 0 {
            other.settle().await;
            assert_same(&reference, &other.painter, &format!("second view, {what}"));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn oe1_a_view_paints_the_terminals_own_screen() {
    let (seeds, steps) = std::env::var("OE1_SEEDS")
        .ok()
        .and_then(|seeds| seeds.parse().ok())
        .map_or((0..12, 60), |seeds| (0..seeds, 200));
    for seed in seeds {
        play(seed, steps).await;
    }
}

fn recorded() -> Vec<Vec<u8>> {
    let hex: String = include_str!("../fixtures/claude-code-kitty-u1.hex")
        .split_whitespace()
        .collect();
    vec![
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect(),
        include_bytes!("../fixtures/codex-pets-kitty.bin").to_vec(),
    ]
}

#[tokio::test(start_paused = true)]
async fn oe1_a_view_paints_recorded_programs() {
    for (cols, rows) in [(80, 24), (37, 11)] {
        for bytes in recorded() {
            let dir = tempfile::tempdir().unwrap();
            let (terminals, _) = open(&dir);
            let id = terminals.open_read_only("oe1", cols, rows).unwrap();
            let mut reference = engine(cols, rows);
            let mut pane = Pane::new(&terminals, &id, cols, rows);
            for chunk in bytes.chunks(bytes.len().div_ceil(40)) {
                terminals.append(&id, chunk).unwrap();
                reference.vt_write(chunk);
                pane.settle().await;
                assert_same(&reference, &pane.painter, "a recorded program");
            }
        }
    }
}

struct Opened {
    _dir: tempfile::TempDir,
    terminals: Terminals,
    id: String,
    pane: Pane,
}

impl Opened {
    async fn with(cols: u16, rows: u16, text: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (terminals, _) = open(&dir);
        let id = terminals.open_read_only("oe", cols, rows).unwrap();
        terminals.append(&id, text.as_bytes()).unwrap();
        let pane = Pane::new(&terminals, &id, cols, rows);
        Self {
            _dir: dir,
            terminals,
            id,
            pane,
        }
    }

    fn print(&self, text: &str) {
        self.terminals.append(&self.id, text.as_bytes()).unwrap();
    }

    async fn at(&mut self, line: Option<u64>) -> Header {
        self.pane.view.place().send_replace(line);
        self.pane.settle().await.expect("the view moves")
    }

    fn row(&self, y: u32) -> String {
        row(&self.pane.painter, y)
    }

    fn text(&self, from: (u64, u16), to: (u64, u16)) -> String {
        let place = |(line, col)| TextPlace { line, col };
        self.terminals
            .text(&self.id, place(from), place(to))
            .unwrap()
    }
}

fn row(terminal: &Terminal, y: u32) -> String {
    let text: String = (0..terminal.cols().unwrap())
        .map(|x| {
            terminal
                .cell_graphemes_at(PointTag::Viewport, PointCoord { x, y })
                .unwrap()
        })
        .collect();
    text.trim_end().to_owned()
}

fn numbered(lines: std::ops::Range<u64>) -> String {
    lines.map(|line| format!("line {line}\r\n")).collect()
}

#[tokio::test(start_paused = true)]
async fn oe2_a_quiet_terminal_answers_at_once_and_a_flood_is_paced() {
    let mut opened = Opened::with(20, 5, "$ ").await;
    opened.pane.settle().await;

    let printed = Instant::now();
    opened.print("k");
    opened.pane.frame().await.expect("the echo's frame");
    assert_eq!(printed.elapsed(), Duration::ZERO, "the echo waits for none");

    let flooding = Instant::now();
    let mut frames = 0;
    for line in 0..400 {
        opened.print(&format!("{line}\r\n"));
        let wait = tokio::time::timeout(Duration::from_millis(1), opened.pane.view.next());
        if let Ok(Some(Output::Bytes { offset, bytes })) = wait.await {
            assert_eq!(offset, opened.pane.offset);
            opened.pane.offset += bytes.len() as u64;
            opened.pane.painter.vt_write(&bytes);
            frames += 1;
        }
    }
    let most = flooding.elapsed().as_millis() / 8 + 1;
    assert!(
        (10..=most).contains(&frames),
        "{frames} frames, at most {most}"
    );
    opened.pane.settle().await;
    assert_eq!(
        opened.row(3),
        "399",
        "the last frame shows the final screen"
    );
}

#[tokio::test(start_paused = true)]
async fn oe2_a_held_frame_waits_for_its_end_or_one_second() {
    let mut opened = Opened::with(20, 3, "before").await;
    opened.pane.settle().await;
    opened.print("\x1b[?2026h\r\x1b[Khalf");
    let short = Duration::from_millis(500);
    assert!(
        tokio::time::timeout(short, opened.pane.view.next())
            .await
            .is_err()
    );
    opened.print("\x1b[?2026l");
    opened.pane.frame().await.expect("the whole frame");
    assert_eq!(opened.row(0), "half");

    let held = Instant::now();
    opened.print("\x1b[?2026h\r\x1b[Kstuck");
    opened
        .pane
        .frame()
        .await
        .expect("a program that never ends");
    assert_eq!(opened.row(0), "stuck");
    assert!(held.elapsed() >= Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn oe4_the_first_frame_is_the_whole_screen_and_no_scrollback() {
    let mut opened = Opened::with(80, 24, &numbered(0..10_000)).await;
    let first = opened.pane.frame().await.expect("a first frame");
    let text = String::from_utf8_lossy(&first);
    assert!(!text.contains("line 9976"), "scrollback in the first frame");
    assert_eq!(opened.row(0), "line 9977");
    assert_eq!(opened.row(22), "line 9999");
    let header = header(&first);
    assert_eq!((header.first, header.top, header.end), (0, 9977, 10_001));
    assert!(opened.pane.frame().await.is_none(), "one frame is enough");
}

#[tokio::test(start_paused = true)]
async fn oe5_scrolled_rows_stay_still_past_the_scrollback_limit() {
    let mut opened = Opened::with(20, 5, &numbered(0..9_000)).await;
    let mut live = Pane::new(&opened.terminals, &opened.id, 20, 5);
    opened.pane.settle().await;
    let header = opened.at(Some(8_000)).await;
    assert_eq!((header.top, opened.row(0).as_str()), (8_000, "line 8000"));

    for from in (9_000..30_000).step_by(1_000) {
        opened.print(&numbered(from..from + 1_000));
        let scrolled = opened.pane.settle().await.unwrap();
        live.settle().await;
        assert_eq!(scrolled.top, scrolled.first.max(8_000));
        assert_eq!(opened.row(0), format!("line {}", scrolled.top));
        assert_eq!(row(&live.painter, 0), format!("line {}", from + 996));
    }
    assert_eq!(opened.at(Some(25_345)).await.top, 25_345);
    assert_eq!(opened.row(4), "line 25349");
    let oldest = opened.at(Some(0)).await;
    assert!(oldest.first > 8_000 && oldest.top == oldest.first);
    assert_eq!(opened.at(None).await.top, 29_996);
    assert_eq!(opened.at(Some(29_000)).await.top, 29_000);
    assert_eq!(opened.at(Some(99_999)).await.top, 29_996);
    opened.print("more\r\n");
    let followed = opened.pane.settle().await.unwrap();
    assert_eq!(followed.top, 29_997, "it follows");
}

#[tokio::test(start_paused = true)]
async fn oe5_two_scrolled_views_both_show_a_live_row_that_changes() {
    let mut opened = Opened::with(20, 5, &numbered(0..50)).await;
    let mut other = Pane::new(&opened.terminals, &opened.id, 20, 5);
    other.view.place().send_replace(Some(43));
    opened.at(Some(44)).await;
    other.settle().await;

    opened.print("\x1b[HX");
    opened.pane.settle().await;
    other.settle().await;
    assert_eq!(opened.row(2), "Xine 46");
    assert_eq!(row(&other.painter, 3), "Xine 46");
}

#[tokio::test(start_paused = true)]
async fn oe5_lines_keep_their_place_through_a_resize_and_a_clear() {
    let long = "x".repeat(30);
    let text: String = (0..50).map(|line| format!("{line} {long}\r\n")).collect();
    let mut opened = Opened::with(40, 5, &text).await;
    opened.pane.settle().await;
    opened.at(Some(20)).await;
    opened
        .terminals
        .resize_read_only(&opened.id, 20, 5)
        .unwrap();
    let narrow = opened.pane.settle().await.unwrap();
    assert!(opened.row(0).starts_with("20 x"), "a resize keeps the text");
    assert_eq!((narrow.first, narrow.top), (0, 40));

    opened.print("\x1b[?1049h\x1b[Hfull screen");
    let alternate = opened.pane.settle().await.unwrap();
    assert!(alternate.alternate);
    assert_eq!(opened.row(0), "full screen");
    opened.print("\x1b[?1049l");
    assert_eq!(opened.pane.settle().await.unwrap().top, 40);

    opened.print("\x1b[3J");
    let cleared = opened.pane.settle().await.unwrap();
    assert_eq!(
        cleared.first,
        narrow.end - 5,
        "a cleared line's number is not used again"
    );
    assert_eq!(cleared.top, cleared.first);
    opened.print(&numbered(0..10));
    let after = opened.pane.settle().await.unwrap();
    assert_eq!(
        (after.first, after.top),
        (cleared.first, cleared.first + 10)
    );
}

#[tokio::test(start_paused = true)]
async fn oe3_a_view_reads_what_a_quiet_terminal_printed() {
    let opened = Opened::with(10, 3, "").await;
    let (terminals, id) = (&opened.terminals, &opened.id);
    let printed = async || terminals.list().await.iter().any(|info| info.printed);
    opened.print("shown");
    assert!(!printed().await);
    drop(opened.pane);
    terminals.append(id, b"quiet").unwrap();
    assert!(printed().await);
    let _view = terminals.subscribe_view(id, None).unwrap();
    assert!(!printed().await);
}

#[tokio::test(start_paused = true)]
async fn oe6_text_joins_wrapped_rows_and_ends_lines_as_a_copy_does() {
    let mut opened = Opened::with(10, 3, "first   \r\nabcdefghijKLM  \r\n漢字 end\r\n").await;
    opened.pane.settle().await;
    assert_eq!(
        opened.text((0, 0), (3, 9)),
        "first\nabcdefghijKLM\n漢字 end"
    );
    assert_eq!(opened.text((1, 8), (2, 1)), "ijKL");
    assert_eq!(opened.text((3, 0), (99, 0)), "漢字 end");
    assert_eq!(opened.text((50, 0), (99, 0)), "");

    opened.print(&numbered(0..12_000));
    assert_eq!(
        opened.text((11_000, 0), (11_001, 9)),
        "line 10996\nline 10997"
    );
}

#[tokio::test(start_paused = true)]
async fn oe5_a_frame_says_whether_its_top_row_continues_the_row_above() {
    let wrapped = format!("abcdefghijKLM\r\n{}", numbered(0..9));
    let mut opened = Opened::with(10, 3, &wrapped).await;
    opened.pane.settle().await;
    for (line, joined) in [(0, false), (1, true), (2, false), (1, true)] {
        let header = opened.at(Some(line)).await;
        assert_eq!((header.top, header.joined), (line, joined));
    }
    opened
        .terminals
        .resize_read_only(&opened.id, 20, 3)
        .unwrap();
    let wide = opened.pane.settle().await.unwrap();
    assert!(!wide.joined, "a wider row holds the whole line");
    opened.at(None).await;

    opened.print("\x1b[H\x1b[2J\x1b[3JabcdefghijklmnopqrstUVW\r\n\r\n");
    let header = opened.pane.settle().await.unwrap();
    assert_eq!((header.top - header.first, header.joined), (1, true));
    opened.print("\x1b[3J");
    let header = opened.pane.settle().await.unwrap();
    assert_eq!(opened.row(0), "UVW");
    assert!(!header.joined, "no row above it is kept");
}

#[tokio::test(start_paused = true)]
async fn oe4_a_view_starts_at_the_line_it_is_asked_for() {
    let opened = Opened::with(20, 5, &numbered(0..200)).await;
    for (line, top) in [(100, 100), (9_999, 196), (0, 0)] {
        let mut pane = Pane::new(&opened.terminals, &opened.id, 20, 5);
        pane.view = opened
            .terminals
            .subscribe_view(&opened.id, Some(line))
            .unwrap();
        let first = pane.frame().await.expect("a first frame");
        assert_eq!(header(&first).top, top);
        assert_eq!(row(&pane.painter, 0), format!("line {top}"));
        assert!(pane.frame().await.is_none(), "one frame is enough");
    }
}

fn copies(frame: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(frame)
        .split("\x1b]52;")
        .skip(1)
        .map(|rest| rest.split('\x07').next().unwrap().to_owned())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn oe8_a_programs_copy_reaches_each_view_in_one_frame() {
    let mut opened = Opened::with(20, 5, "\x1b]52;c;b2xk\x07shown").await;
    let mut other = Pane::new(&opened.terminals, &opened.id, 20, 5);
    for pane in [&mut opened.pane, &mut other] {
        let first = pane.frame().await.unwrap();
        assert!(copies(&first).is_empty(), "a new view repeats no copy");
    }
    opened.print("\x1b]52;c;b25l\x07\x1b]52;p;bm8=\x07\x1b]52;c;!\x07\x1b]52;c;dHdv");
    opened.print("\x07");
    for pane in [&mut opened.pane, &mut other] {
        let mut seen = Vec::new();
        while let Some(frame) = pane.frame().await {
            seen.extend(copies(&frame));
        }
        assert_eq!(seen, ["c;b25l", "c;", "c;dHdv"]);
    }
    opened.print("\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;a2l0dHk=\x1b\\\x1b]5522;type=wdata\x1b\\");
    opened.print("\x1b[2Jrepaint");
    let frame = opened.pane.frame().await.unwrap();
    assert!(
        copies(&frame).is_empty(),
        "a repaint repeats no copy, and OSC 5522 copies nothing"
    );
}

fn command(text: &str, output: &str, exit: u8) -> String {
    format!("\x1b]133;A\x07$ \x1b]133;B\x07{text}\r\n\x1b]133;C\x07{output}\x1b]133;D;{exit}\x07")
}

#[tokio::test(start_paused = true)]
async fn u514_turns_are_the_rows_of_each_marked_command() {
    let turn = |first, last, exit, cwd: &str, command: &str| Turn {
        first,
        last,
        exit,
        cwd: Some(cwd.to_owned()),
        command: Some(command.to_owned()),
    };
    let running = "\x1b]133;A\x07$ \x1b]133;B\x07sleep 9\r\n\x1b]133;C\x07";
    let shown = [
        "\x1b]7;file://host/work\x07",
        &command("ls", "a\r\nb\r\n", 0),
        "\x1b]7;file://host/other%20one\x1b\\",
        &command("false", "no\r\n", 1),
        running,
    ]
    .concat();
    let mut opened = Opened::with(20, 4, "").await;
    let (head, tail) = shown.split_at(shown.len() - 4);
    opened.print(head);
    let before = opened.pane.settle().await.unwrap().turns;
    opened.print(tail);
    let after = opened.pane.settle().await.unwrap().turns;
    assert!(after > before, "a frame says that the turns changed");
    let expected = [
        turn(0, Some(2), Some(0), "/work", "ls"),
        turn(3, Some(4), Some(1), "/other one", "false"),
        turn(5, None, None, "/other one", "sleep 9"),
    ];
    let read = |opened: &Opened| opened.terminals.turns(&opened.id).unwrap();
    assert_eq!(read(&opened), expected);

    opened.print("\x1b[?1049h\x1b]133;A\x07full screen");
    assert_eq!(read(&opened), expected, "the primary screen's turns stay");
    opened.print("\x1b[?1049l");
    assert!(opened.pane.settle().await.is_none(), "nothing changed");

    opened.print(&numbered(0..30_000));
    assert_eq!(read(&opened), [], "rows no longer kept have no turn");
    opened.print(&command("ls", "a\r\n", 0));
    let first = opened.pane.settle().await.unwrap().end - 3;
    let last = read(&opened).pop().unwrap();
    assert_eq!((last.first, last.last), (first, Some(first + 1)));

    opened.print("\x1b[H\x1b[2J");
    opened.print(&command("clean", "", 0));
    let left: Vec<_> = read(&opened).into_iter().map(|turn| turn.command).collect();
    assert_eq!(
        left,
        [Some("clean".to_owned())],
        "an erased row has no turn"
    );
}

#[tokio::test(start_paused = true)]
async fn u514_a_turn_keeps_its_rows_when_the_width_changes() {
    let long = "x".repeat(30);
    let shown = [command(&long, "a\r\n", 0), command("pwd", "/work\r\n", 0)].concat();
    let mut opened = Opened::with(40, 5, &shown).await;
    let wide = opened.pane.settle().await.unwrap().turns;
    opened
        .terminals
        .resize_read_only(&opened.id, 10, 5)
        .unwrap();
    assert!(opened.pane.settle().await.unwrap().turns > wide);
    let turns = opened.terminals.turns(&opened.id).unwrap();
    let rows: Vec<_> = turns.iter().map(|turn| (turn.first, turn.last)).collect();
    assert_eq!(rows, [(0, Some(4)), (5, Some(6))]);
    assert_eq!(turns[0].command.as_deref(), Some(long.as_str()));
}

async fn painted_until(view: &mut ViewStream, shown: impl Fn(&Terminal) -> bool) {
    let mut painter = engine(80, 24);
    tokio::time::timeout(PATIENCE, async {
        while !shown(&painter) {
            let Some(Output::Bytes { bytes, .. }) = view.next().await else {
                panic!("a view sends only bytes")
            };
            painter.vt_write(&bytes);
        }
    })
    .await
    .expect("the rows show");
}

#[tokio::test]
async fn oe8_a_terminal_only_views_show_answers_its_program_once() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let script = "stty raw -echo; dd bs=1 count=1 2>/dev/null; printf '\\033[3;7H\\033[6n'; \
                  head -c 6 | tr '\\033' E; printf ' then '; sleep 60";
    for (raw, read) in [(false, "E[3;7R then"), (true, "typed! then")] {
        let mut spawned = terminals.spawn(sh(dir.path(), script)).await.unwrap();
        let mut view = terminals.subscribe_view(&spawned.id, None).unwrap();
        if raw {
            terminals.write(&spawned.id, b"k").await.unwrap();
            until_printed(&mut spawned.output, "[6n").await;
            terminals.write(&spawned.id, b"typed!").await.unwrap();
        } else {
            drop(spawned.output);
            terminals.write(&spawned.id, b"k").await.unwrap();
        }
        painted_until(&mut view, |painter| row(painter, 2).ends_with(read)).await;
    }
}

#[tokio::test]
async fn oe8_a_colour_question_gets_the_colour_of_the_scheme_of_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let script = "stty raw -echo; while dd bs=1 count=1 2>/dev/null; do printf '\\033]4;9;?\\033\\\\'; \
                  head -c 26 | tr '\\033' E; printf '\\r\\n'; done";
    let spawned = terminals.spawn(sh(dir.path(), script)).await.unwrap();
    drop(spawned.output);
    let mut view = terminals.subscribe_view(&spawned.id, None).unwrap();
    for (at, scheme) in [Scheme::Light, Scheme::Dark].into_iter().enumerate() {
        let mut palette = vec!["#000000".to_owned(); 16];
        palette[9] = format!("#{at}a{at}b{at}c");
        let params = SchemeParams {
            scheme,
            background: "#ffffff".into(),
            foreground: "#000000".into(),
            cursor: "#000000".into(),
            palette,
        };
        terminals.set_scheme(params).await.unwrap();
        terminals.write(&spawned.id, b"k").await.unwrap();
        let told = format!("E]4;9;rgb:{at}a{at}a/{at}b{at}b/{at}c{at}cE\\");
        painted_until(&mut view, |painter| {
            row(painter, at as u32).ends_with(&told)
        })
        .await;
    }
}

#[tokio::test]
async fn oe4_a_terminal_whose_program_ended_still_shows_and_scrolls() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut spawned = terminals.spawn(sh(dir.path(), "seq 1 50")).await.unwrap();
    while spawned.output.next().await.is_some() {}
    let mut view = terminals.subscribe_view(&spawned.id, None).unwrap();
    painted_until(&mut view, |painter| row(painter, 22) == "50").await;
    view.place().send_replace(Some(0));
    painted_until(&mut view, |painter| row(painter, 0) == "1").await;
}
