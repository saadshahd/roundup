use contracts::agent::FinalTextKind;
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;
use std::sync::Arc;

use crate::{AgentAdapter, Folded, Observation, View};

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Running,
    Exited,
    Stopped,
    Failed,
}

pub(crate) type Reader = fn(Option<Kind>, &Value) -> Option<(Kind, String)>;

pub(crate) type ScreenReader = fn(&[String]) -> Option<(Kind, String)>;

pub(crate) enum ProgramAction {
    Ignore,
    Move(Kind, String),
    Defer {
        kind: Kind,
        label: String,
        defer_ms: i64,
    },
}

pub(crate) type ProgramReader =
    fn(Option<Kind>, bool, Status, Option<terminal::BlockedKind>) -> ProgramAction;

pub(crate) fn blocked_label(label: String, blocked: Option<terminal::BlockedKind>) -> String {
    if !label.trim().is_empty() {
        return label;
    }
    match blocked {
        Some(terminal::BlockedKind::Permission) => "needs permission",
        Some(terminal::BlockedKind::Question) => "asks a question",
        Some(terminal::BlockedKind::Auth) => "needs sign-in",
        None => "needs input",
    }
    .to_owned()
}

fn stop_record(label: &str) -> WaitingRecord {
    WaitingRecord {
        weight: Weight::Deep,
        stop: true,
        ask: crate::stop_judge::readable(crate::stop_judge::question(label)),
        keys: None,
        was_doing: None,
    }
}

fn program_record(
    status: &Status,
    blocked: Option<terminal::BlockedKind>,
) -> Option<WaitingRecord> {
    if status.kind != Kind::NeedsYou {
        return None;
    }
    if blocked.is_none() {
        return Some(stop_record(&status.label));
    }
    if blocked != Some(terminal::BlockedKind::Permission) {
        return None;
    }
    let line = status
        .label
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty());
    Some(WaitingRecord {
        weight: Weight::Quick,
        stop: false,
        ask: line.and_then(crate::stop_judge::readable),
        keys: Some(vec!["y".to_owned(), "n".to_owned()]),
        was_doing: None,
    })
}

struct Deferred {
    at: i64,
    kind: Kind,
    label: String,
}

pub(crate) struct ProgramFold {
    reader: Option<Reader>,
    program_reader: Option<ProgramReader>,
    screen_reader: Option<ScreenReader>,
    status: Option<Status>,
    record: Option<WaitingRecord>,
    worked: bool,
    interrupted: bool,
    deferred: Option<Deferred>,
    model_needs: Option<Status>,
    ending: Ending,
    stop_is_idle: bool,
    finished: u64,
    active_at: i64,
    open_tools: u32,
    clock: Box<dyn Fn() -> i64 + Send>,
}

impl ProgramFold {
    fn new(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        let active_at = clock();
        Self {
            reader: None,
            program_reader: None,
            screen_reader: None,
            status: None,
            record: None,
            worked: false,
            interrupted: false,
            deferred: None,
            model_needs: None,
            ending: Ending::Running,
            stop_is_idle: false,
            finished: 0,
            active_at,
            open_tools: 0,
            clock: Box::new(clock),
        }
    }

    fn starting(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        let mut adapter = Self::new(clock);
        adapter.settle(Kind::Working, "starting".into(), false);
        adapter
    }

    fn settle(&mut self, kind: Kind, label: String, finishing: bool) -> Option<Status> {
        if kind == Kind::NeedsYou && !crate::stop_judge::readable_label(&label) {
            return None;
        }
        self.deferred = None;
        self.model_needs = None;
        if self.status.as_ref().map(|s| s.kind) != Some(kind) {
            self.interrupted = false;
        }
        if kind == Kind::Working {
            self.worked = true;
        }
        let finish = finishing
            && self
                .status
                .as_ref()
                .is_some_and(|status| status.kind == Kind::Working)
            && matches!(kind, Kind::Idle | Kind::Done);
        let since = match &self.status {
            Some(current) if current.kind == kind => current.since,
            _ => (self.clock)(),
        };
        let finished = self.finished + u64::from(finish);
        let next = Status {
            kind,
            label,
            since,
            finished: finished.to_string(),
            waiting: if kind == Kind::NeedsYou {
                self.record.take().map(Box::new)
            } else {
                None
            },
        };
        if self.status.as_ref() == Some(&next) {
            return None;
        }
        self.finished = finished;
        self.status = Some(next.clone());
        Some(next)
    }

    fn exit(&mut self, code: Option<i32>) -> Option<Status> {
        if matches!(self.ending, Ending::Stopped | Ending::Failed) {
            return None;
        }
        self.deferred = None;
        self.ending = Ending::Exited;
        match code {
            Some(0) if self.stop_is_idle => self.settle_stop(),
            Some(0) if self.status.as_ref().is_some_and(|s| s.kind == Kind::Done) => None,
            Some(0) => self.settle(Kind::Done, "exited 0".into(), true),
            Some(code) => self.settle(Kind::Error, format!("exited {code}"), false),
            None => self.settle(Kind::Error, "exited by signal".into(), false),
        }
    }

    fn settle_stop(&mut self) -> Option<Status> {
        match self.status.as_ref().map(|s| (s.kind, s.label.clone())) {
            Some((Kind::Done | Kind::NeedsYou, _)) => None,
            _ => self.settle(Kind::Idle, "stopped".into(), false),
        }
    }

    fn delivered(&mut self) -> Option<Status> {
        let idle = self.status.as_ref().is_some_and(|s| s.kind == Kind::Idle);
        if self.ending != Ending::Running || !idle {
            return None;
        }
        self.settle(Kind::Working, "working".into(), false)
    }

    fn fold(&mut self, observation: Observation) -> Option<Status> {
        match observation {
            Observation::Exit { code } => self.exit(code),
            Observation::Stopped if self.ending != Ending::Running => None,
            Observation::Stopped => {
                self.deferred = None;
                self.ending = Ending::Stopped;
                if self.stop_is_idle {
                    self.settle_stop()
                } else {
                    self.settle(Kind::Done, "stopped".into(), false)
                }
            }
            Observation::Failed(_) if self.ending != Ending::Running => None,
            Observation::Failed(label) => {
                self.deferred = None;
                self.ending = Ending::Failed;
                self.settle(Kind::Error, label, false)
            }
            Observation::Program { status, blocked } if self.ending == Ending::Running => {
                let folded = self.fold_program(status, blocked);
                self.record = None;
                folded
            }
            Observation::Program { .. } => None,
            Observation::Tick if self.ending == Ending::Running => {
                let due = self
                    .deferred
                    .as_ref()
                    .is_some_and(|entry| (self.clock)() >= entry.at);
                if !due {
                    return self.stall();
                }
                let entry = self.deferred.take()?;
                self.settle(entry.kind, entry.label, true)
            }
            Observation::Signal(payload) if self.ending == Ending::Running => {
                self.active_at = (self.clock)();
                let unstalled = self.clear_stall();
                self.count_tools(&payload);
                self.deferred.take_if(|entry| entry.kind == Kind::Idle);
                let current = self.status.as_ref().map(|s| s.kind);
                let Some((kind, label)) = self.reader.and_then(|read| read(current, &payload))
                else {
                    return unstalled;
                };
                self.settle(kind, label, true)
            }
            Observation::ScreenAsked { from, label }
                if self.ending == Ending::Running
                    && self.status.as_ref().is_some_and(|s| s.kind == from) =>
            {
                let prior = self.status.clone();
                self.record = Some(stop_record(&label));
                let next = self.settle(Kind::NeedsYou, label, false);
                self.record = None;
                if next.is_some() {
                    self.model_needs = prior;
                }
                next
            }
            Observation::Screen(lines) if self.ending == Ending::Running => {
                let (kind, label) = self.screen_reader.and_then(|read| read(&lines))?;
                if kind == Kind::NeedsYou {
                    self.record = Some(stop_record(&label));
                }
                let next = self.settle(kind, label, false);
                self.record = None;
                next
            }
            Observation::Output if self.ending == Ending::Running => {
                let prior = self.model_needs.take()?;
                self.settle(prior.kind, prior.label, false)
            }
            Observation::Delivered => self.delivered(),
            Observation::QuietPrompt => None,
            Observation::Interrupted => {
                self.interrupted = true;
                None
            }
            Observation::Finished(finished) => {
                self.finished = finished;
                if let Some(status) = &mut self.status {
                    status.finished = finished.to_string();
                }
                None
            }
            Observation::Restored(status) => {
                self.worked = true;
                self.interrupted = status.kind == Kind::Working;
                self.status = Some(Status {
                    finished: self.finished.to_string(),
                    ..status
                });
                None
            }
            _ => None,
        }
    }

    fn count_tools(&mut self, payload: &Value) {
        match payload.get("hookEventName").and_then(Value::as_str) {
            Some("PreToolUse") => self.open_tools += 1,
            Some("PostToolUse") => self.open_tools = self.open_tools.saturating_sub(1),
            Some("PreInvocation" | "Stop" | "SessionStart") => self.open_tools = 0,
            _ => {}
        }
    }

    fn stalled(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working && s.label == crate::STALLED)
    }

    fn stall(&mut self) -> Option<Status> {
        let quiet = self.quiet_since()?;
        (!self.stalled() && (self.clock)() - quiet >= crate::STALL_MS)
            .then(|| self.settle(Kind::Working, crate::STALLED.into(), false))
            .flatten()
    }

    fn clear_stall(&mut self) -> Option<Status> {
        self.stalled()
            .then(|| self.settle(Kind::Working, "working".into(), false))
            .flatten()
    }

    fn quiet_since(&self) -> Option<i64> {
        (self.reader.is_some()
            && self.ending == Ending::Running
            && self.open_tools == 0
            && self
                .status
                .as_ref()
                .is_some_and(|status| status.kind == Kind::Working))
        .then_some(self.active_at)
    }

    fn fold_program(
        &mut self,
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    ) -> Option<Status> {
        self.record = program_record(&status, blocked);
        let working = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working);
        if self.interrupted && self.reader.is_some() && working && status.kind == Kind::Idle {
            return self.settle(Kind::Idle, "idle".into(), false);
        }
        if let Some(read) = self.program_reader {
            let current = self.status.as_ref().map(|s| s.kind);
            match read(current, self.worked, status, blocked) {
                ProgramAction::Ignore => {
                    self.deferred = None;
                    None
                }
                ProgramAction::Move(kind, label) => self.settle(kind, label, false),
                ProgramAction::Defer {
                    kind,
                    label,
                    defer_ms,
                } => {
                    if kind == Kind::NeedsYou && !crate::stop_judge::readable_label(&label) {
                        self.deferred = None;
                        return None;
                    }
                    let now = (self.clock)();
                    let at = self
                        .deferred
                        .as_ref()
                        .filter(|entry| entry.kind == kind)
                        .map_or(now + defer_ms, |entry| entry.at);
                    if now >= at {
                        self.settle(kind, label, false)
                    } else {
                        self.deferred = Some(Deferred { at, kind, label });
                        None
                    }
                }
            }
        } else if self.reader.is_none() {
            let label = if status.kind == Kind::NeedsYou {
                blocked_label(status.label, blocked)
            } else {
                status.label
            };
            self.settle(status.kind, label, true)
        } else {
            None
        }
    }

    fn view(&self) -> View {
        View {
            status: self.status.clone(),
            finished: self.finished,
            final_text: FinalTextKind::Unknown,
            turn: None,
            completed_turn: None,
            completed: None,
            compactions: 0,
            retained: None,
            ended: self.ending != Ending::Running,
            status_source: match (self.reader.is_some(), self.program_reader.is_some()) {
                (true, true) => crate::StatusSource::HooksAndProgram,
                (true, false) => crate::StatusSource::Hooks,
                (false, _) => crate::StatusSource::Program,
            },
            next_due: self
                .deferred
                .as_ref()
                .map(|entry| entry.at)
                .into_iter()
                .chain(
                    self.quiet_since()
                        .filter(|_| !self.stalled())
                        .map(|at| at + crate::STALL_MS),
                )
                .min(),
            needs_snapshot: false,
            quiet_since: self.quiet_since(),
            last_signal: self.reader.is_some().then_some(self.active_at),
            unclear: None,
            commands: Arc::default(),
            commands_asked: true,
            reads_screen: self.screen_reader.is_some(),
            waits: Vec::new(),
        }
    }
}

impl AgentAdapter for ProgramFold {
    fn observe(&mut self, observation: Observation) -> Folded {
        let changed = self.fold(observation);
        Folded {
            changed,
            completion_changed: false,
            view: self.view(),
        }
    }
}

pub(crate) fn hooked(
    clock: impl Fn() -> i64 + Send + 'static,
    read: Reader,
    program: ProgramReader,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::new(clock);
    adapter.reader = Some(read);
    adapter.program_reader = Some(program);
    adapter.settle(Kind::Idle, "idle".into(), false);
    let view = adapter.view();
    (Box::new(adapter), view)
}

pub(crate) fn hooked_working(
    clock: impl Fn() -> i64 + Send + 'static,
    read: Reader,
    program: ProgramReader,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::new(clock);
    adapter.reader = Some(read);
    adapter.program_reader = Some(program);
    adapter.settle(Kind::Working, "working".into(), false);
    adapter.worked = false;
    let view = adapter.view();
    (Box::new(adapter), view)
}

#[cfg(feature = "test-support")]
pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let adapter = ProgramFold::starting(clock);
    let view = adapter.view();
    (Box::new(adapter), view)
}

pub(crate) fn starting_reading_screen(
    clock: impl Fn() -> i64 + Send + 'static,
    read: ScreenReader,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::starting(clock);
    adapter.screen_reader = Some(read);
    let view = adapter.view();
    (Box::new(adapter), view)
}

pub(crate) fn starting_stop_idle(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::starting(clock);
    adapter.stop_is_idle = true;
    let view = adapter.view();
    (Box::new(adapter), view)
}
