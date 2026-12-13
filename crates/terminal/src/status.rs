use std::sync::Arc;

use super::{Error, Locked, Shared, Terminals, within};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

const REPORT_MAX: usize = 4096;
const MSG_ENCODED_MAX: usize = 2732;
const MSG_DECODED_MAX: usize = 2048;
const TITLE_ENCODED_MAX: usize = 256;
const TITLE_DECODED_MAX: usize = 192;
const ID_MAX_BYTES: usize = 128;
const ID_MAX_LEVELS: usize = 8;
pub const RECORDS_MAX: usize = 256;

const REPORT: &[u8] = b"7501;";
const PROMPT: &[u8] = b"133;A";
const MARKS: &[u8] = b"133;";
const QUERY: &[u8] = b"7501;?";
const REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error,clear:kinds=permission,question,auth";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: String,
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
    pub applied: f64,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub terminal: String,
    pub records: Vec<Arc<Record>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Terminator {
    Bel,
    St,
}

impl Terminator {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Bel => b"\x07",
            Self::St => b"\x1b\\",
        }
    }
}

#[derive(Default)]
enum Scan {
    #[default]
    Ground,
    Esc,
    Osc,
    OscEsc,
}

#[derive(Default)]
pub(crate) struct Outcome {
    pub reply: Vec<u8>,
    pub changes: Vec<Vec<Arc<Record>>>,
}

#[derive(Default)]
pub(crate) struct Mirror {
    scan: Scan,
    payload: Vec<u8>,
    ignore: bool,
    records: Vec<Arc<Record>>,
    prompt_free: bool,
}

impl Mirror {
    pub fn feed(&mut self, bytes: &[u8], now: f64) -> Outcome {
        let mut out = Outcome::default();
        let mut at = 0;
        while at < bytes.len() {
            if matches!(self.scan, Scan::Ground) {
                match within(bytes, at..).iter().position(|&byte| byte == 0x1b) {
                    Some(esc) => at += esc,
                    None => break,
                }
            }
            let Some(&byte) = bytes.get(at) else { break };
            self.step(byte, now, &mut out);
            at += 1;
        }
        out
    }

    fn step(&mut self, byte: u8, now: f64, out: &mut Outcome) {
        match self.scan {
            Scan::Ground => {
                if byte == 0x1b {
                    self.scan = Scan::Esc;
                }
            }
            Scan::Esc => match byte {
                b']' => {
                    self.scan = Scan::Osc;
                    self.payload.clear();
                    self.ignore = false;
                }
                b'c' => {
                    self.scan = Scan::Ground;
                    if self.drop_where(|_| true) {
                        out.changes.push(self.records.clone());
                    }
                }
                0x1b => {}
                _ => self.scan = Scan::Ground,
            },
            Scan::Osc => match byte {
                0x07 => self.end(Terminator::Bel, now, out),
                0x1b => self.scan = Scan::OscEsc,
                0x18 | 0x1a => self.scan = Scan::Ground,
                _ => self.collect(byte),
            },
            Scan::OscEsc => {
                if byte == b'\\' {
                    self.end(Terminator::St, now, out);
                } else {
                    self.scan = Scan::Esc;
                    self.step(byte, now, out);
                }
            }
        }
    }

    fn collect(&mut self, byte: u8) {
        if self.ignore {
            return;
        }
        if self.payload.len() == REPORT_MAX {
            self.ignore = true;
            self.payload.clear();
            return;
        }
        self.payload.push(byte);
        let wanted =
            |known: &[u8]| known.starts_with(&self.payload) || self.payload.starts_with(known);
        if self.payload.len() <= REPORT.len()
            && !wanted(REPORT)
            && !wanted(PROMPT)
            && !wanted(MARKS)
        {
            self.ignore = true;
            self.payload.clear();
        }
    }

    fn end(&mut self, terminator: Terminator, now: f64, out: &mut Outcome) {
        self.scan = Scan::Ground;
        if self.ignore {
            return;
        }
        let payload = std::mem::take(&mut self.payload);
        match payload.strip_prefix(MARKS).and_then(|mark| mark.first()) {
            Some(b'B') => self.prompt_free = true,
            Some(b'A' | b'C' | b'D') => self.prompt_free = false,
            _ => {}
        }
        if payload == QUERY {
            out.reply.extend_from_slice(REPLY);
            out.reply.extend_from_slice(terminator.bytes());
        } else if let Some(report) = payload.strip_prefix(REPORT) {
            if self.apply(report, now) {
                out.changes.push(self.records.clone());
            }
        } else if (payload == PROMPT || payload.starts_with(b"133;A;")) && self.drop_running() {
            out.changes.push(self.records.clone());
        }
        self.payload = payload;
        self.payload.clear();
    }

    pub fn claim_prompt(&mut self) -> bool {
        std::mem::take(&mut self.prompt_free)
    }

    pub fn records(&self) -> Vec<Arc<Record>> {
        self.records.clone()
    }

    pub fn exited(&mut self) -> Option<Vec<Arc<Record>>> {
        self.drop_running().then(|| self.records.clone())
    }

    fn drop_running(&mut self) -> bool {
        self.drop_where(|record| {
            matches!(record.state, ProgramState::Working | ProgramState::Blocked)
        })
    }

    fn drop_where(&mut self, gone: impl Fn(&Record) -> bool) -> bool {
        let before = self.records.len();
        self.records.retain(|record| !gone(record));
        self.records.len() != before
    }

    fn apply(&mut self, pairs: &[u8], now: f64) -> bool {
        let Some(report) = Report::parse(pairs) else {
            return false;
        };
        let Some(state) = report.state else {
            return false;
        };
        let Some(state) = state else {
            let id = report.id;
            let below = format!("{id}/");
            return self.drop_where(|record| {
                id.is_empty() || record.id == id || record.id.starts_with(&below)
            });
        };
        let kind = report.kind.filter(|_| state == ProgramState::Blocked);
        let record = Arc::new(Record {
            id: report.id,
            state,
            kind,
            progress: report.progress,
            app: report.app,
            title: report.title,
            msg: report.msg,
            applied: now,
        });
        self.records.retain(|old| old.id != record.id);
        if self.records.len() == RECORDS_MAX {
            self.records.remove(0);
        }
        self.records.push(record);
        true
    }
}

struct Report {
    state: Option<Option<ProgramState>>,
    kind: Option<BlockedKind>,
    id: String,
    progress: Option<u8>,
    app: Option<String>,
    title: Option<String>,
    msg: Option<String>,
}

impl Report {
    fn parse(pairs: &[u8]) -> Option<Self> {
        let mut report = Self {
            state: None,
            kind: None,
            id: String::new(),
            progress: None,
            app: None,
            title: None,
            msg: None,
        };
        for pair in pairs.split(|&byte| byte == b':') {
            let Some(at) = pair.iter().position(|&byte| byte == b'=') else {
                continue;
            };
            let (key, value) = (within(pair, ..at), within(pair, at + 1..));
            match key {
                b"state" => {
                    report.state = match value {
                        b"idle" => Some(Some(ProgramState::Idle)),
                        b"working" => Some(Some(ProgramState::Working)),
                        b"done" => Some(Some(ProgramState::Done)),
                        b"blocked" => Some(Some(ProgramState::Blocked)),
                        b"error" => Some(Some(ProgramState::Error)),
                        b"clear" => Some(None),
                        _ => report.state,
                    }
                }
                b"kind" => {
                    report.kind = match value {
                        b"permission" => Some(BlockedKind::Permission),
                        b"question" => Some(BlockedKind::Question),
                        b"auth" => Some(BlockedKind::Auth),
                        _ => report.kind,
                    }
                }
                b"id" => {
                    if value.len() > ID_MAX_BYTES
                        || value.split(|&b| b == b'/').count() > ID_MAX_LEVELS
                    {
                        return None;
                    }
                    if let Some(id) = line(value)
                        && id.split('/').all(|level| !level.is_empty())
                    {
                        report.id = id;
                    }
                }
                b"progress" => {
                    if !value.is_empty()
                        && value.iter().all(u8::is_ascii_digit)
                        && let Ok(percent) = std::str::from_utf8(value).unwrap_or("").parse::<u8>()
                        && percent <= 100
                    {
                        report.progress = Some(percent);
                    }
                }
                b"app" => report.app = line(value).or(report.app),
                b"title" => {
                    report.title =
                        text(value, TITLE_ENCODED_MAX, TITLE_DECODED_MAX)?.or(report.title)
                }
                b"msg" => {
                    report.msg = text(value, MSG_ENCODED_MAX, MSG_DECODED_MAX)?.or(report.msg)
                }
                _ => {}
            }
        }
        Some(report)
    }
}

fn line(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.chars().any(char::is_control)).then(|| text.to_owned())
}

fn text(value: &[u8], encoded_max: usize, decoded_max: usize) -> Option<Option<String>> {
    if value.len() > encoded_max {
        return None;
    }
    let decoded = STANDARD.decode(value).ok()?;
    if decoded.len() > decoded_max {
        return None;
    }
    Some(line(&decoded))
}

impl Shared {
    pub(super) fn changed(&self, number: u64, records: Vec<Arc<Record>>) {
        let _ = self.status.send(Arc::new(Change {
            terminal: number.to_string(),
            records,
        }));
    }

    pub(super) fn program_exited(&self, number: u64) -> Result<(), Error> {
        let screen = self
            .table()?
            .get(&number)
            .map(|entry| Arc::clone(&entry.screen));
        let records = match screen {
            Some(screen) => screen.locked("terminal screen lock")?.status.exited(),
            None => None,
        };
        if let Some(records) = records {
            self.changed(number, records);
        }
        Ok(())
    }
}

impl Terminals {
    pub fn subscribe_status(&self) -> tokio::sync::broadcast::Receiver<Arc<Change>> {
        self.shared.status.subscribe()
    }

    pub fn status_records(&self) -> Vec<Change> {
        let Ok(table) = self.shared.table() else {
            return Vec::new();
        };
        let screens: Vec<(u64, Arc<std::sync::Mutex<super::ScreenState>>)> = table
            .iter()
            .map(|(number, entry)| (*number, Arc::clone(&entry.screen)))
            .collect();
        drop(table);
        screens
            .into_iter()
            .filter_map(|(number, screen)| {
                let records = screen.locked("terminal screen lock").ok()?.status.records();
                Some(Change {
                    terminal: number.to_string(),
                    records,
                })
            })
            .collect()
    }

    #[cfg(feature = "test-support")]
    pub fn feed_status_for_test(&self, id: &str, bytes: &[u8]) {
        let Ok(number) = id.parse::<u64>() else {
            return;
        };
        let screen = self
            .shared
            .table()
            .ok()
            .and_then(|table| table.get(&number).map(|entry| Arc::clone(&entry.screen)));
        let Some(screen) = screen else {
            return;
        };
        let Ok(mut state) = screen.locked("terminal screen lock") else {
            return;
        };
        let outcome = state.status.feed(bytes, (self.shared.clock)());
        drop(state);
        for records in outcome.changes {
            self.shared.changed(number, records);
        }
    }
}
