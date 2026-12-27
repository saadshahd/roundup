use std::io::Write as _;
use std::sync::{MutexGuard, Weak};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use contracts::terminal::{TextPlace, Turn};
use ghostty_vt::{
    Cursor, Format, Formatter, Mode, PointCoord, PointTag, Screen, ScrollViewport, Terminal,
    TrackedGridRef,
};
use tokio::time::{Instant, sleep_until, timeout_at};

use super::*;

mod board;
mod lines;
mod modes;
mod pictures;
mod row;
mod turns;

use board::Board;
pub(super) use lines::Lines;
use modes::Modes;
pub(super) use pictures::{Pictures, RowMove};
use row::Row;
pub(super) use row::may_join;
pub(super) use turns::Turns;

const FRAME_GAP: Duration = Duration::from_millis(8);
const LONGEST_HOLD: Duration = Duration::from_secs(1);
const COPIES_WAITING: usize = 16;

pub(super) struct Views {
    board: Weak<Mutex<Board>>,
    shown: bool,
    copies: broadcast::Sender<Arc<str>>,
    pub(super) resized: watch::Sender<()>,
}

impl Default for Views {
    fn default() -> Self {
        Self {
            board: Weak::default(),
            shown: false,
            copies: broadcast::Sender::new(COPIES_WAITING),
            resized: watch::Sender::default(),
        }
    }
}

impl Views {
    pub(super) fn pass_copies(&self, texts: &[Vec<u8>]) {
        if self.copies.receiver_count() == 0 {
            return;
        }
        for text in texts {
            let copy = format!("\x1b]52;c;{}\x07", STANDARD.encode(text));
            let _ = self.copies.send(copy.into());
        }
    }

    pub(super) fn answer(&self, readers: usize) -> bool {
        self.shown && readers <= self.board.strong_count()
    }

    fn board(&mut self) -> Result<Arc<Mutex<Board>>, Error> {
        if let Some(board) = self.board.upgrade() {
            return Ok(board);
        }
        let board = Arc::new(Mutex::new(Board::new().map_err(failed)?));
        self.board = Arc::downgrade(&board);
        Ok(board)
    }
}

enum Place {
    Following,
    Line(u64),
    Held(TrackedGridRef),
}

enum Step {
    Frame(Vec<u8>),
    Same,
    Held(Instant),
}

#[derive(Clone, PartialEq)]
struct Header {
    cols: u16,
    rows: u16,
    first: u64,
    top: u64,
    end: u64,
    alternate: bool,
    joined: bool,
    turns: u64,
}

struct Sent {
    header: Header,
    modes: Modes,
    rows: Vec<Arc<Row>>,
    pictures: pictures::Shown,
    cursor: Option<(u16, u16)>,
    visible: bool,
    shape: u8,
}

pub struct ViewStream {
    screen: Arc<Mutex<ScreenState>>,
    board: Arc<Mutex<Board>>,
    place: Place,
    output: Option<broadcast::Receiver<Chunk>>,
    copies: broadcast::Receiver<Arc<str>>,
    resized: watch::Receiver<()>,
    asked: watch::Receiver<Option<u64>>,
    asking: ViewPlace,
    sent: Option<Sent>,
    offset: u64,
    painted: Option<Instant>,
    holding: Option<Instant>,
}

impl ViewStream {
    pub fn place(&self) -> ViewPlace {
        self.asking.clone()
    }

    async fn paced(&mut self) {
        if let Some(painted) = self.painted {
            sleep_until(painted + FRAME_GAP).await;
        }
    }

    pub async fn next(&mut self) -> Option<Output> {
        let mut woken = self.sent.is_none();
        loop {
            if !woken {
                self.woken().await;
            }
            self.paced().await;
            self.skip_queued();
            match self.step() {
                Ok(Step::Frame(bytes)) => {
                    self.painted = Some(Instant::now());
                    let offset = self.offset;
                    self.offset += bytes.len() as u64;
                    return Some(Output::Bytes {
                        offset,
                        bytes: bytes.into(),
                    });
                }
                Ok(Step::Same) => woken = false,
                Ok(Step::Held(until)) => {
                    let _ = timeout_at(until, self.woken()).await;
                    woken = true;
                }
                Err(err) => {
                    log::warn!("a Terminal view stopped: {err}");
                    return None;
                }
            }
        }
    }

    async fn woken(&mut self) {
        let printed = async {
            match &mut self.output {
                Some(output) => output.recv().await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            chunk = printed => {
                if matches!(chunk, Err(broadcast::error::RecvError::Closed)) {
                    self.output = None;
                }
            }
            Ok(()) = self.resized.changed() => {}
            Ok(()) = self.asked.changed() => self.asked.mark_changed(),
        }
    }

    fn skip_queued(&mut self) {
        use broadcast::error::TryRecvError;
        while let Some(output) = &mut self.output {
            match output.try_recv() {
                Ok(_) | Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Closed) => self.output = None,
            }
        }
    }

    fn step(&mut self) -> Result<Step, Error> {
        if self.asked.has_changed().unwrap_or(false) {
            self.place = self
                .asked
                .borrow_and_update()
                .map_or(Place::Following, Place::Line);
        }
        let board = Arc::clone(&self.board);
        let screen = Arc::clone(&self.screen);
        let mut board = board.locked("terminal view lock")?;
        let mut state = screen.locked("terminal screen lock")?;
        let (terminal, _) = engine(&mut state)?.view_parts();
        if terminal.mode(Mode::SynchronizedOutput) == Ok(true) && self.output.is_some() {
            let until = *self.holding.get_or_insert_with(Instant::now) + LONGEST_HOLD;
            if Instant::now() < until {
                return Ok(Step::Held(until));
            }
        } else {
            self.holding = None;
        }
        if engine(&mut state)?.take_joined() {
            board.forget().map_err(failed)?;
        }
        let copies = waiting_copies(&mut self.copies);
        let screen = engine(&mut state)?;
        let header = header(screen, &mut self.place).map_err(failed)?;
        let pictures = screen.pictures().shown(&header);
        let (terminal, _) = screen.view_parts();
        let modes = Modes::read(terminal).map_err(failed)?;
        let scrolled = usize::try_from(header.top - header.first)
            .ok()
            .filter(|_| !header.alternate && !matches!(self.place, Place::Following));
        let now = match scrolled {
            Some(row) => read_scrolled(row, header, modes, pictures, board, state),
            None => read_live(header, modes, pictures, board, state),
        }?;
        Ok(match now.frame(self.sent.as_ref(), &copies) {
            Some(frame) => {
                self.sent = Some(now);
                Step::Frame(frame)
            }
            None => Step::Same,
        })
    }
}

fn read_scrolled(
    row: usize,
    header: Header,
    modes: Modes,
    pictures: pictures::Shown,
    mut board: MutexGuard<'_, Board>,
    mut state: MutexGuard<'_, ScreenState>,
) -> Result<Sent, Error> {
    let (terminal, _) = engine(&mut state)?.view_parts();
    board.note(terminal).map_err(failed)?;
    let shape = shape(&board).map_err(failed)?;
    drop(board);
    let mut scrolled = Board::new().map_err(failed)?;
    read_at(terminal, &mut scrolled, row).map_err(failed)?;
    drop(state);
    let (cursor, visible) = cursor_of(&scrolled).map_err(failed)?;
    Ok(Sent {
        rows: scrolled.draw(header.cols).map_err(failed)?,
        cursor,
        visible,
        header,
        modes,
        pictures,
        shape,
    })
}

fn read_live(
    header: Header,
    modes: Modes,
    pictures: pictures::Shown,
    mut board: MutexGuard<'_, Board>,
    mut state: MutexGuard<'_, ScreenState>,
) -> Result<Sent, Error> {
    let (terminal, _) = engine(&mut state)?.view_parts();
    board.read(terminal).map_err(failed)?;
    drop(state);
    let (cursor, visible) = cursor_of(&board).map_err(failed)?;
    Ok(Sent {
        rows: board.draw(header.cols).map_err(failed)?,
        cursor,
        visible,
        shape: shape(&board).map_err(failed)?,
        header,
        modes,
        pictures,
    })
}

impl Sent {
    fn frame(&self, sent: Option<&Self>, copies: &str) -> Option<Vec<u8>> {
        let mut out = b"\x1b[?2026h".to_vec();
        let Header {
            cols,
            rows,
            first,
            top,
            end,
            alternate,
            joined,
            turns,
        } = &self.header;
        let (alternate, joined) = (u8::from(*alternate), u8::from(*joined));
        let _ = write!(
            out,
            "\x1b]7502;{cols};{rows};{first};{top};{end};{alternate};{joined};{turns}\x07"
        );
        let unchanged = out.len();
        out.extend_from_slice(copies.as_bytes());
        self.modes
            .write_changes(&mut out, sent.map(|sent| &sent.modes));
        let same_size = sent.filter(|sent| (sent.header.cols, sent.header.rows) == (*cols, *rows));
        row::paint_changed(
            &mut out,
            &self.rows,
            same_size.map_or(&[], |sent| &sent.rows),
        );
        self.pictures
            .write_changes(&mut out, same_size.map(|sent| &sent.pictures));
        if sent.map(|sent| sent.shape) != Some(self.shape) {
            let _ = write!(out, "\x1b[{} q", self.shape);
        }
        if sent.map(|sent| sent.visible) != Some(self.visible) {
            let _ = write!(out, "\x1b[?25{}", if self.visible { 'h' } else { 'l' });
        }
        if out.len() == unchanged
            && sent.is_some_and(|sent| sent.header == self.header && sent.cursor == self.cursor)
        {
            return None;
        }
        if let Some((x, y)) = self.cursor {
            let _ = write!(out, "\x1b[{};{}H", y.saturating_add(1), x.saturating_add(1));
        }
        out.extend_from_slice(b"\x1b[?2026l");
        Some(out)
    }
}

fn waiting_copies(copies: &mut broadcast::Receiver<Arc<str>>) -> String {
    use broadcast::error::TryRecvError;
    std::iter::from_fn(|| {
        loop {
            match copies.try_recv() {
                Ok(copy) => return Some(copy),
                Err(TryRecvError::Lagged(_)) => {}
                Err(TryRecvError::Empty | TryRecvError::Closed) => return None,
            }
        }
    })
    .fold(String::new(), |all, copy| all + &copy)
}

fn header(
    screen: &mut screen::ScreenEngine,
    place: &mut Place,
) -> Result<Header, ghostty_vt::Error> {
    let turns = screen.turn_changes();
    let (terminal, lines) = screen.view_parts();
    let terminal = &*terminal;
    let (cols, rows) = (terminal.cols()?, terminal.rows()?);
    let live = lines.live(terminal);
    let alternate = terminal.active_screen()? == Screen::Alternate;
    let first = if alternate { live } else { lines.first() };
    let top = if alternate {
        live
    } else {
        place.settle(terminal, first, live)
    };
    Ok(Header {
        cols,
        rows,
        first,
        top,
        end: live + u64::from(rows),
        alternate,
        joined: top > first
            && terminal.row_wrapped_continuation(PointTag::Screen, row_at(top - first))?,
        turns,
    })
}

impl Place {
    fn settle(&mut self, terminal: &Terminal, first: u64, live: u64) -> u64 {
        let line = match self {
            Self::Following => return live,
            Self::Line(line) => (*line).max(first),
            Self::Held(mark) => match lines::row_of(mark) {
                Some(row) if first + row < live => return first + row,
                Some(_) => live,
                None => first,
            },
        };
        if line < live
            && let Ok(mark) = terminal.tracked_grid_ref(
                PointTag::Screen,
                PointCoord {
                    x: 0,
                    y: row_at(line - first),
                },
            )
        {
            *self = Self::Held(mark);
            return line;
        }
        *self = Self::Following;
        live
    }
}

fn read_at(
    terminal: &mut Terminal,
    scrolled: &mut Board,
    row: usize,
) -> Result<(), ghostty_vt::Error> {
    terminal.scroll_viewport(ScrollViewport::Row(row))?;
    let read = scrolled.read(terminal);
    terminal.scroll_viewport(ScrollViewport::Bottom)?;
    read
}

fn cursor_of(board: &Board) -> Result<(Option<(u16, u16)>, bool), ghostty_vt::Error> {
    let cursor = board.cursor()?;
    Ok((
        cursor.map(|Cursor { x, y, .. }| (x, y)),
        cursor.is_some_and(|cursor| cursor.visible),
    ))
}

fn shape(board: &Board) -> Result<u8, ghostty_vt::Error> {
    Ok(board.cursor()?.as_ref().map_or(0, modes::cursor_shape))
}

fn engine(state: &mut ScreenState) -> Result<&mut screen::ScreenEngine, Error> {
    if !state.snapshot_available {
        return Err(Error::conflict(
            "the Terminal's screen is too large to show",
        ));
    }
    state
        .ensure_parser()
        .ok_or_else(|| Error::internal("terminal screen parser stopped"))
}

fn failed(err: ghostty_vt::Error) -> Error {
    Error::internal(format!("terminal view: {err}"))
}

impl Terminals {
    pub fn subscribe_view(&self, id: &str, line: Option<u64>) -> Result<ViewStream, RpcError> {
        Ok(self.subscribe_view_in(id, line)?)
    }

    fn subscribe_view_in(&self, id: &str, line: Option<u64>) -> Result<ViewStream, Error> {
        let number = parse_terminal_number(id)?;
        let (screen, output) = self
            .shared
            .table()?
            .get(&number)
            .map(|entry| {
                let output = entry.output.as_ref().map(broadcast::Sender::subscribe);
                (Arc::clone(&entry.screen), output)
            })
            .ok_or_else(|| Error::not_found(format!("terminal {id}")))?;
        let mut state = screen.locked("terminal screen lock")?;
        engine(&mut state)?;
        let board = state.views.board()?;
        state.views.shown = true;
        let resized = state.views.resized.subscribe();
        let copies = state.views.copies.subscribe();
        drop(state);
        let (asking, asked) = watch::channel(None);
        Ok(ViewStream {
            screen,
            board,
            place: line.map_or(Place::Following, Place::Line),
            output,
            copies,
            resized,
            asked,
            asking,
            sent: None,
            offset: 0,
            painted: None,
            holding: None,
        })
    }

    pub fn text(&self, id: &str, from: TextPlace, to: TextPlace) -> Result<String, RpcError> {
        Ok(self.text_in(id, from, to)?)
    }

    fn text_in(&self, id: &str, from: TextPlace, to: TextPlace) -> Result<String, Error> {
        let screen = self.screen(id)?;
        let mut state = screen.locked("terminal screen lock")?;
        let screen = engine(&mut state)?;
        let header = header(screen, &mut Place::Following).map_err(failed)?;
        let (terminal, _) = screen.view_parts();
        text_between(terminal, &header, from, to).map_err(failed)
    }

    pub fn turns(&self, id: &str) -> Result<Vec<Turn>, RpcError> {
        Ok(self.turns_in(id)?)
    }

    fn turns_in(&self, id: &str) -> Result<Vec<Turn>, Error> {
        let screen = self.screen(id)?;
        let mut state = screen.locked("terminal screen lock")?;
        Ok(engine(&mut state)?.turns())
    }
}

fn text_between(
    terminal: &Terminal,
    header: &Header,
    from: TextPlace,
    to: TextPlace,
) -> Result<String, ghostty_vt::Error> {
    let last_col = header.cols.saturating_sub(1);
    if to.line < header.first
        || from.line >= header.end
        || (from.line, from.col) > (to.line, to.col)
    {
        return Ok(String::new());
    }
    let from = if from.line < header.first {
        (header.first, 0)
    } else {
        (from.line, from.col.min(last_col))
    };
    let to = if to.line >= header.end {
        (header.end - 1, last_col)
    } else {
        (to.line, to.col.min(last_col))
    };
    let point = |(line, x): (u64, u16)| PointCoord {
        x,
        y: row_at(line - header.first),
    };
    read_text(terminal, point(from), point(to))
}

fn row_at(row: u64) -> u32 {
    u32::try_from(row).unwrap_or(u32::MAX)
}

fn read_text(
    terminal: &Terminal,
    from: PointCoord,
    to: PointCoord,
) -> Result<String, ghostty_vt::Error> {
    let chosen = terminal.select_range(PointTag::Screen, from, PointTag::Screen, to, false)?;
    let mut formatter = Formatter::new(terminal)?;
    formatter.set_format(Format::Plain)?;
    formatter.set_unwrap(true)?;
    formatter.set_trim(true)?;
    formatter.set_selection(Some(&chosen))?;
    Ok(String::from_utf8_lossy(&formatter.format()?).into_owned())
}
