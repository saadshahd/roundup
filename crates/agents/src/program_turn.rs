use std::collections::BTreeMap;
use std::path::PathBuf;

use contracts::agent::Wait;
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;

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
pub(crate) enum TurnMove {
    Prompted,
    Continued,
    Asked(String),
    Ended(String),
    AgentOpened(OpenAgent),
    AgentClosed(String),
}

#[derive(Clone, Copy)]
pub(crate) struct Dialog {
    pub(crate) label: &'static str,
    pub(crate) shown: fn(&[String]) -> bool,
}

#[derive(Clone, Copy)]
pub(crate) struct TurnReader {
    pub(crate) read: fn(&Value) -> Option<TurnMove>,
    pub(crate) dialog: Dialog,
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

    pub(crate) fn reported(status: Status, blocked: Option<terminal::BlockedKind>) -> Self {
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

    fn asks_in_terminal(question: &str) -> Self {
        Self {
            kind: Kind::NeedsYou,
            label: question.to_owned(),
            record: Some(WaitingRecord {
                weight: Weight::Deep,
                stop: false,
                ask: readable(question),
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
    question: Option<String>,
    closing: Option<String>,
    dialog: bool,
    look_until: Option<i64>,
    agents: BTreeMap<String, OpenAgent>,
}

impl Turn {
    pub(crate) fn new(reader: TurnReader, report: Shown) -> Self {
        Self {
            reader,
            report,
            ended: false,
            question: None,
            closing: None,
            dialog: false,
            look_until: None,
            agents: BTreeMap::new(),
        }
    }

    pub(crate) fn shown(&self) -> Shown {
        if matches!(self.report.kind, Kind::NeedsYou | Kind::Error) {
            return self.report.clone();
        }
        if let Some(question) = &self.question {
            return Shown::asks_in_terminal(question);
        }
        if self.report.kind == Kind::Working {
            return self.report.clone();
        }
        if self.dialog {
            return Shown::asks_in_terminal(self.reader.dialog.label);
        }
        if let Some(question) = &self.closing {
            let label = stop_judge::label(question);
            return Shown {
                kind: Kind::NeedsYou,
                record: Some(stop_record(&label)),
                label,
            };
        }
        match self.waits() {
            Some(wait) => Shown::plain(Kind::Working, format!("{WAITING_ON}{}", wait.name)),
            None => self.report.clone(),
        }
    }

    pub(crate) fn waits(&self) -> Option<Wait> {
        crate::waits::background_agents(self.agents.len())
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
            Kind::Idle | Kind::Done if worked => self.look_until = Some(now + LOOK_MS),
            Kind::Idle | Kind::Done => {}
            _ => self.leave_dialog(),
        }
        self.report = report;
    }

    pub(crate) fn hook(&mut self, payload: &Value) {
        match (self.reader.read)(payload) {
            None => {}
            Some(TurnMove::Prompted) => {
                self.ended = false;
                self.question = None;
                self.closing = None;
                self.leave_dialog();
            }
            Some(TurnMove::Continued) => {
                self.ended = false;
                self.closing = None;
            }
            Some(TurnMove::Asked(question)) => {
                self.question = Some(readable(&question).unwrap_or_else(|| {
                    blocked_label(String::new(), Some(terminal::BlockedKind::Question))
                }));
            }
            Some(TurnMove::Ended(message)) => {
                self.ended = true;
                self.closing = match rules(&message) {
                    Verdict::Asks(question) => Some(question),
                    Verdict::Reports | Verdict::Unclear => None,
                };
            }
            Some(TurnMove::AgentOpened(agent)) => {
                self.agents.insert(agent.id.clone(), agent);
            }
            Some(TurnMove::AgentClosed(id)) => {
                self.agents.remove(&id);
            }
        }
    }

    pub(crate) fn screen(&mut self, lines: &[String], now: i64) {
        let shown = (self.reader.dialog.shown)(lines);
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
        self.dialog || self.look_until.is_some()
    }

    fn leave_dialog(&mut self) {
        self.dialog = false;
        self.look_until = None;
    }

    pub(crate) fn close(&mut self) {
        self.agents.clear();
        self.leave_dialog();
    }

    pub(crate) fn restore(&mut self, status: &Status) {
        let idle = Shown::plain(Kind::Idle, "idle");
        let asks = |record: &WaitingRecord| !record.stop && record.keys.is_none();
        let label = status.label.clone();
        if stop_judge::stop_asks(status.kind, &label) {
            self.closing = Some(stop_judge::question(&label).to_owned());
            self.report = idle;
        } else if status.kind == Kind::NeedsYou && label == self.reader.dialog.label {
            self.dialog = true;
            self.report = idle;
        } else if status.kind == Kind::NeedsYou && status.waiting.as_deref().is_some_and(asks) {
            self.question = Some(label);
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
