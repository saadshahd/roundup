use std::collections::BTreeMap;
use std::path::PathBuf;

use contracts::agent::Wait;
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;
use terminal::BlockedKind;

use crate::closing::{Verdict, readable, rules};
use crate::program_fold::{blocked_label, program_record, stop_record};
use crate::stop_judge;

const LOOK_MS: i64 = 2_000;
const WAITING_ON: &str = "waiting on ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpenAgent {
    pub(crate) id: String,
    pub(crate) turn: String,
    pub(crate) log: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct OpenShell {
    pub(crate) id: String,
    pub(crate) command: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TurnMove {
    Prompted,
    Continued,
    Asked(String),
    Ended(String),
    Working,
    Rested(String),
    RestedOverWork(String),
    RestedFailed(String),
    Failed(String),
    AskOpened(String, Shown),
    AskClosed(String),
    AgentOpened(OpenAgent),
    AgentClosed(String),
    ShellOpened(OpenShell),
    ShellClosed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct Dialog {
    pub(crate) label: &'static str,
    pub(crate) shown: fn(&[String]) -> bool,
}

type Broken = fn(&[String]) -> Option<&'static str>;

#[derive(Clone, Copy)]
pub(crate) struct TurnReader {
    pub(crate) read: fn(&Value) -> Option<TurnMove>,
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
    dialog: bool,
    look_until: Option<i64>,
    agents: BTreeMap<String, OpenAgent>,
    shells: Vec<(OpenShell, i64)>,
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
            dialog: false,
            look_until: None,
            agents: BTreeMap::new(),
            shells: Vec::new(),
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
        if let Some(dialog) = self.reader.dialog.filter(|_| self.dialog) {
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
                let command = wait.command.as_ref().map(|command| format!("`{command}`"));
                let name = command.unwrap_or_else(|| wait.name.clone());
                Shown::plain(Kind::Working, format!("{WAITING_ON}{name}"))
            }
            None => self.report.clone(),
        }
    }

    pub(crate) fn waits(&self) -> Vec<Wait> {
        let shells = self.shells.iter().enumerate();
        shells
            .map(|(index, (shell, since))| crate::waits::shell(index, &shell.command, *since))
            .chain(crate::waits::background_agents(self.agents.len()))
            .collect()
    }

    pub(crate) fn open_agents(&self) -> Vec<OpenAgent> {
        self.agents.values().cloned().collect()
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
        self.over_work = false;
    }

    fn finish(&mut self, message: &str) {
        self.ended = true;
        self.closing = match rules(message) {
            Verdict::Asks(question) => Some(question),
            Verdict::Reports | Verdict::Unclear => None,
        };
    }

    pub(crate) fn hook(&mut self, payload: &Value, now: i64) {
        match (self.reader.read)(payload) {
            None => {}
            Some(TurnMove::Prompted) => {
                self.go_on();
                self.question = None;
                self.leave_dialog();
            }
            Some(TurnMove::Continued) => self.go_on(),
            Some(TurnMove::Working) => {
                self.go_on();
                if self.report.kind != Kind::NeedsYou {
                    self.report(Shown::plain(Kind::Working, "working"), now);
                }
            }
            Some(TurnMove::Asked(question)) => {
                self.question = Some(Shown::question_in_terminal(&question));
            }
            Some(TurnMove::AskOpened(id, ask)) => self.asks.push((id, ask)),
            Some(TurnMove::AskClosed(id)) => {
                self.asks.retain(|(open, _)| *open != id);
                self.question = None;
                self.report(Shown::plain(Kind::Working, "working"), now);
            }
            Some(TurnMove::Ended(message)) => self.finish(&message),
            Some(TurnMove::Rested(message)) => {
                self.asks.clear();
                self.question = None;
                self.finish(&message);
                self.report(Shown::plain(Kind::Idle, "idle"), now);
            }
            Some(TurnMove::RestedOverWork(message)) => {
                if let Verdict::Asks(question) = rules(&message) {
                    if self.report.kind != Kind::NeedsYou {
                        self.report(Shown::plain(Kind::Idle, "idle"), now);
                    }
                    self.closing = Some(question);
                    self.over_work = true;
                }
            }
            Some(TurnMove::RestedFailed(label)) => {
                self.follow(Shown::plain(Kind::Idle, "idle"), now);
                self.failed = Some(label);
            }
            Some(TurnMove::Failed(label)) => self.failed = Some(label),
            Some(TurnMove::AgentOpened(agent)) => {
                self.agents.insert(agent.id.clone(), agent);
            }
            Some(TurnMove::AgentClosed(id)) => {
                self.agents.remove(&id);
            }
            Some(TurnMove::ShellOpened(shell)) => self.shells.push((shell, now)),
            Some(TurnMove::ShellClosed(id)) => self.shells.retain(|(shell, _)| shell.id != id),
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
        if self.dialog && !shown {
            self.look_until = Some(now + LOOK_MS);
        }
        self.dialog = shown;
    }

    pub(crate) fn tick(&mut self, now: i64) {
        self.look_until = self.look_until.filter(|until| now < *until);
    }

    pub(crate) fn look_until(&self) -> Option<i64> {
        self.look_until
    }

    pub(crate) fn reads_screen(&self) -> bool {
        self.reader.broken.is_some() || self.dialog || self.look_until.is_some()
    }

    fn leave_dialog(&mut self) {
        self.dialog = false;
        self.look_until = None;
    }

    pub(crate) fn close(&mut self) {
        self.agents.clear();
        self.shells.clear();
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
            self.dialog = true;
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
