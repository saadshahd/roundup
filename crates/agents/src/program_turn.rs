use std::collections::BTreeMap;
use std::path::PathBuf;

use contracts::agent::{Wait, WaitKind};
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use terminal::BlockedKind;

use crate::closing::{Verdict, readable, rules};
use crate::program_fold::{blocked_label, program_record, stop_record};
use crate::stop_judge;

const LOOK_MS: i64 = 2_000;
const WAITING_ON: &str = "waiting on ";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum AgentTurn {
    On(String),
    After(String),
    Over(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Subagent {
    pub(crate) id: String,
    pub(crate) turn: AgentTurn,
    pub(crate) log: PathBuf,
}

impl Subagent {
    fn is_open(&self) -> bool {
        !matches!(self.turn, AgentTurn::Over(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OpenShell {
    pub(crate) id: String,
    pub(crate) command: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LoggedCommand {
    pub(crate) id: String,
    pub(crate) log: PathBuf,
    pub(crate) read_to: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnWork {
    subagents: BTreeMap<String, Subagent>,
    shells: Vec<(OpenShell, i64)>,
    #[serde(default)]
    commands: Vec<LoggedCommand>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TurnMove {
    Prompted,
    Continued,
    Asked(String),
    AskDropped,
    Ended(String),
    Planned(String),
    Working,
    Rested(String),
    RestedOverWork(String),
    RestedFailed(String),
    Failed(String),
    AskOpened(String, Shown),
    AskClosed(String),
    AgentOpened(Subagent),
    AgentClosed { id: String, turn: String },
    AgentResumed(String),
    ShellOpened(OpenShell),
    ShellClosed(String),
    CommandClosed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct Dialog {
    pub(crate) label: &'static str,
    pub(crate) shown: fn(&[String]) -> bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DialogState {
    Closed,
    Expected,
    Open,
}

type Broken = fn(&[String]) -> Option<&'static str>;

type RunningCommands = fn(&Value) -> Option<Vec<LoggedCommand>>;

#[derive(Clone, Copy)]
pub(crate) struct TurnReader {
    pub(crate) read: fn(&Value) -> Option<TurnMove>,
    pub(crate) running: Option<RunningCommands>,
    pub(crate) retitled: Option<fn(&str, &str) -> Option<TurnMove>>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) broken: Option<Broken>,
    pub(crate) stop_is_idle: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) kind: Kind,
    pub(crate) label: String,
    pub(crate) record: Option<WaitingRecord>,
}

impl Shown {
    pub(crate) fn plain(kind: Kind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            record: None,
        }
    }

    pub(crate) fn reported(status: Status, blocked: Option<BlockedKind>) -> Self {
        let record = program_record(&status, blocked);
        let label = if status.kind == Kind::NeedsYou {
            blocked_label(status.label, blocked)
        } else {
            status.label
        };
        Self {
            kind: status.kind,
            label,
            record,
        }
    }

    pub(crate) fn question_in_terminal(question: &str) -> Self {
        let label = readable(question)
            .unwrap_or_else(|| blocked_label(String::new(), Some(BlockedKind::Question)));
        Self::asks_in_terminal(&label, Weight::Deep)
    }

    pub(crate) fn permission_in_terminal() -> Self {
        let label = blocked_label(String::new(), Some(BlockedKind::Permission));
        Self::asks_in_terminal(&label, Weight::Quick)
    }

    fn asks_in_terminal(label: &str, weight: Weight) -> Self {
        Self {
            kind: Kind::NeedsYou,
            label: label.to_owned(),
            record: Some(WaitingRecord {
                weight,
                stop: false,
                ask: readable(label),
                keys: None,
                was_doing: None,
            }),
        }
    }
}

pub(crate) struct Turn {
    reader: TurnReader,
    report: Shown,
    ended: bool,
    failed: Option<String>,
    asks: Vec<(String, Shown)>,
    question: Option<Shown>,
    closing: Option<String>,
    over_work: bool,
    dialog: DialogState,
    look_until: Option<i64>,
    title: String,
    work: TurnWork,
}

impl Turn {
    pub(crate) fn new(reader: TurnReader, report: Shown) -> Self {
        Self {
            reader,
            report,
            ended: false,
            failed: None,
            asks: Vec::new(),
            question: None,
            closing: None,
            over_work: false,
            dialog: DialogState::Closed,
            look_until: None,
            title: String::new(),
            work: TurnWork::default(),
        }
    }

    pub(crate) fn shown(&self) -> Shown {
        if matches!(self.report.kind, Kind::NeedsYou | Kind::Error) {
            return self.report.clone();
        }
        let open = self.asks.first().map(|(_, ask)| ask);
        if let Some(ask) = open.or(self.question.as_ref()) {
            return ask.clone();
        }
        if self.report.kind == Kind::Working {
            return self.report.clone();
        }
        if let Some(failure) = &self.failed {
            return Shown::plain(Kind::Error, failure.clone());
        }
        if let Some(dialog) = self.open_dialog() {
            return Shown::asks_in_terminal(dialog.label, Weight::Deep);
        }
        if let Some(question) = &self.closing {
            let label = stop_judge::label(question);
            return Shown {
                kind: Kind::NeedsYou,
                record: Some(stop_record(&label)),
                label,
            };
        }
        match self.waits().first() {
            Some(wait) => {
                let name = match (&wait.command, wait.kind) {
                    (Some(command), _) => format!("`{command}`"),
                    (None, WaitKind::Shell) => "a background command".to_owned(),
                    (None, _) => wait.name.clone(),
                };
                Shown::plain(Kind::Working, format!("{WAITING_ON}{name}"))
            }
            None => self.report.clone(),
        }
    }

    pub(crate) fn waits(&self) -> Vec<Wait> {
        let shells = self.work.shells.iter().enumerate();
        let unnamed = self.work.shells.len()..self.work.shells.len() + self.work.commands.len();
        shells
            .map(|(index, (shell, since))| crate::waits::shell(index, &shell.command, *since))
            .chain(unnamed.map(crate::waits::unnamed_shell))
            .chain(crate::waits::background_agents(self.open_agents().len()))
            .collect()
    }

    pub(crate) fn open_agents(&self) -> Vec<Subagent> {
        let subagents = self.work.subagents.values();
        subagents.filter(|agent| agent.is_open()).cloned().collect()
    }

    pub(crate) fn open_commands(&self) -> Vec<LoggedCommand> {
        self.work.commands.clone()
    }

    pub(crate) fn work(&self) -> Option<TurnWork> {
        (self.work != TurnWork::default()).then(|| self.work.clone())
    }

    pub(crate) fn resume(&mut self, work: TurnWork) {
        self.work = work;
    }

    fn open_dialog(&self) -> Option<Dialog> {
        self.reader
            .dialog
            .filter(|_| self.dialog != DialogState::Closed)
    }

    pub(crate) fn report(&mut self, report: Shown, now: i64) {
        let worked = self.report.kind == Kind::Working;
        let interrupted = worked && report.kind == Kind::Idle && !self.ended;
        if interrupted {
            self.question = None;
            self.closing = None;
        }
        match report.kind {
            Kind::Idle | Kind::Done if worked && self.reader.dialog.is_some() => {
                self.look_until = Some(now + LOOK_MS)
            }
            Kind::Idle | Kind::Done => {}
            Kind::Working if worked => {}
            _ => self.leave_dialog(),
        }
        self.report = report;
    }

    pub(crate) fn follow(&mut self, shown: Shown, now: i64) {
        self.go_on();
        self.question = None;
        self.report(shown, now);
    }

    pub(crate) fn closes(&self) -> bool {
        self.closing.is_some() && self.report.kind != Kind::NeedsYou
    }

    pub(crate) fn asks_over_work(&self) -> bool {
        self.closing.is_some() && self.over_work
    }

    pub(crate) fn work_reported(&mut self, shown: Shown, now: i64) {
        let beside = match shown.kind {
            Kind::Working => Shown::plain(Kind::Idle, "idle"),
            _ => shown,
        };
        self.report(beside, now);
    }

    fn go_on(&mut self) {
        self.ended = false;
        self.failed = None;
        self.closing = None;
        if self.dialog == DialogState::Expected {
            self.dialog = DialogState::Closed;
        }
        self.over_work = false;
    }

    fn finish(&mut self, message: &str) {
        self.ended = true;
        self.closing = match rules(message) {
            Verdict::Asks(question) => Some(question),
            Verdict::Reports | Verdict::Unclear => None,
        };
    }

    pub(crate) fn rests(&self, payload: &Value) -> bool {
        matches!((self.reader.read)(payload), Some(TurnMove::Rested(_)))
    }

    pub(crate) fn hook(&mut self, payload: &Value, now: i64) {
        if let Some(running) = self.reader.running.and_then(|read| read(payload)) {
            self.work.commands = running;
        }
        if let Some(step) = (self.reader.read)(payload) {
            self.step(step, now);
        }
    }

    pub(crate) fn title(&mut self, title: String, now: i64) {
        let before = std::mem::replace(&mut self.title, title);
        let retitled = self.reader.retitled;
        if let Some(step) = retitled.and_then(|read| read(&before, &self.title)) {
            self.step(step, now);
        }
    }

    fn step(&mut self, step: TurnMove, now: i64) {
        match step {
            TurnMove::Prompted => {
                self.go_on();
                self.question = None;
                self.leave_dialog();
            }
            TurnMove::Continued => self.go_on(),
            TurnMove::Working => {
                self.go_on();
                if self.report.kind != Kind::NeedsYou {
                    self.report(Shown::plain(Kind::Working, "working"), now);
                }
            }
            TurnMove::Asked(question) => {
                self.question = Some(Shown::question_in_terminal(&question));
            }
            TurnMove::AskDropped => {
                self.question = None;
                self.closing = None;
            }
            TurnMove::AskOpened(id, ask) => self.asks.push((id, ask)),
            TurnMove::AskClosed(id) => {
                self.asks.retain(|(open, _)| *open != id);
                self.question = None;
                self.report(Shown::plain(Kind::Working, "working"), now);
            }
            TurnMove::Ended(message) => self.finish(&message),
            TurnMove::Planned(message) => {
                self.finish(&message);
                if self.dialog == DialogState::Closed {
                    self.dialog = DialogState::Expected;
                    self.look_until = Some(now + LOOK_MS);
                }
            }
            TurnMove::Rested(message) => {
                self.asks.clear();
                self.question = None;
                self.finish(&message);
                self.report(Shown::plain(Kind::Idle, "idle"), now);
            }
            TurnMove::RestedOverWork(message) => {
                if let Verdict::Asks(question) = rules(&message) {
                    if self.report.kind != Kind::NeedsYou {
                        self.report(Shown::plain(Kind::Idle, "idle"), now);
                    }
                    self.closing = Some(question);
                    self.over_work = true;
                }
            }
            TurnMove::RestedFailed(label) => {
                self.follow(Shown::plain(Kind::Idle, "idle"), now);
                self.failed = Some(label);
            }
            TurnMove::Failed(label) => self.failed = Some(label),
            TurnMove::AgentOpened(agent) => {
                self.work.subagents.insert(agent.id.clone(), agent);
            }
            TurnMove::AgentClosed { id, turn } => {
                if let Some(agent) = self.work.subagents.get_mut(&id) {
                    agent.turn = AgentTurn::Over(turn);
                }
            }
            TurnMove::AgentResumed(id) => {
                if let Some(agent) = self.work.subagents.get_mut(&id)
                    && let AgentTurn::Over(turn) = &agent.turn
                {
                    agent.turn = AgentTurn::After(turn.clone());
                }
            }
            TurnMove::ShellOpened(shell) => self.work.shells.push((shell, now)),
            TurnMove::ShellClosed(id) => self.work.shells.retain(|(shell, _)| shell.id != id),
            TurnMove::CommandClosed(id) => self.work.commands.retain(|command| command.id != id),
        }
    }

    pub(crate) fn screen(&mut self, lines: &[String], now: i64) {
        if let Some(label) = self.reader.broken.and_then(|read| read(lines)) {
            self.report = Shown::plain(Kind::Error, label);
        }
        let shown = self
            .reader
            .dialog
            .is_some_and(|dialog| (dialog.shown)(lines));
        self.dialog = match self.dialog {
            _ if shown => DialogState::Open,
            DialogState::Open => {
                self.look_until = Some(now + LOOK_MS);
                DialogState::Closed
            }
            unseen => unseen,
        };
    }

    pub(crate) fn tick(&mut self, now: i64) {
        self.look_until = self.look_until.filter(|until| now < *until);
        if self.look_until.is_none() && self.dialog == DialogState::Expected {
            self.dialog = DialogState::Closed;
        }
    }

    pub(crate) fn look_until(&self) -> Option<i64> {
        self.look_until
    }

    pub(crate) fn reads_screen(&self) -> bool {
        self.reader.broken.is_some()
            || self.dialog == DialogState::Open
            || self.look_until.is_some()
    }

    fn leave_dialog(&mut self) {
        self.dialog = DialogState::Closed;
        self.look_until = None;
    }

    pub(crate) fn close(&mut self) {
        self.work = TurnWork::default();
        self.leave_dialog();
    }

    pub(crate) fn restore(&mut self, status: &Status) {
        let idle = Shown::plain(Kind::Idle, "idle");
        let asks = |record: &WaitingRecord| !record.stop && record.keys.is_none();
        let label = status.label.clone();
        if stop_judge::stop_asks(status.kind, &label) {
            self.closing = Some(stop_judge::question(&label).to_owned());
            self.report = idle;
        } else if status.kind == Kind::NeedsYou
            && self
                .reader
                .dialog
                .is_some_and(|dialog| dialog.label == label)
        {
            self.dialog = DialogState::Open;
            self.report = idle;
        } else if status.kind == Kind::NeedsYou && status.waiting.as_deref().is_some_and(asks) {
            self.question = Some(Shown {
                kind: status.kind,
                label,
                record: status.waiting.as_deref().cloned(),
            });
            self.report = idle;
        } else if status.kind == Kind::Working && label.starts_with(WAITING_ON) {
            self.report = Shown::plain(Kind::Done, "done");
        } else {
            self.report = Shown {
                kind: status.kind,
                label,
                record: status.waiting.as_deref().cloned(),
            };
        }
    }
}
