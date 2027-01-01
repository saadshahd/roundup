use contracts::agent::FinalTextKind;
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;
use std::sync::Arc;

use crate::program_turn::{Shown, Turn, TurnReader};
use crate::{AgentAdapter, Folded, Observation, Retained, View};

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Running,
    Exited,
    Stopped,
    Failed,
}

pub(crate) struct Before {
    pub(crate) shown: Option<Kind>,
    pub(crate) reported: Option<Kind>,
    pub(crate) worked: bool,
    pub(crate) interrupted: bool,
}

pub(crate) enum ProgramAction {
    Ignore,
    Follow(Shown),
    Defer(Shown, i64),
}

pub(crate) type ProgramReader = fn(&Before, Shown, Option<terminal::BlockedKind>) -> ProgramAction;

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

pub(crate) fn stop_record(label: &str) -> WaitingRecord {
    WaitingRecord {
        weight: Weight::Deep,
        stop: true,
        ask: crate::closing::readable(crate::stop_judge::question(label)),
        keys: None,
        was_doing: None,
    }
}

pub(crate) fn program_record(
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
        ask: line.and_then(crate::closing::readable),
        keys: Some(vec!["y".to_owned(), "n".to_owned()]),
        was_doing: None,
    })
}

struct Deferred {
    at: i64,
    shown: Shown,
}

pub(crate) struct ProgramFold {
    program_reader: Option<ProgramReader>,
    turn: Option<Turn>,
    status: Option<Status>,
    record: Option<WaitingRecord>,
    worked: bool,
    interrupted: bool,
    reported: Option<Kind>,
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
            program_reader: None,
            turn: None,
            status: None,
            record: None,
            worked: false,
            interrupted: false,
            reported: None,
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

    fn settle_turn(&mut self, change: impl FnOnce(&mut Turn, i64)) -> Option<Status> {
        let now = (self.clock)();
        let turn = self.turn.as_mut()?;
        let before = turn.shown();
        change(turn, now);
        let shown = turn.shown();
        if shown == before && (self.model_needs.is_some() || self.deferred.is_some()) {
            return None;
        }
        self.settle_shown(shown, true)
    }

    fn settle_shown(&mut self, shown: Shown, finishing: bool) -> Option<Status> {
        self.record = shown.record;
        let next = self.settle(shown.kind, shown.label, finishing);
        self.record = None;
        next
    }

    fn end(&mut self, ending: Ending) {
        self.deferred = None;
        self.ending = ending;
        if let Some(turn) = &mut self.turn {
            turn.close();
        }
    }

    fn exit(&mut self, code: Option<i32>) -> Option<Status> {
        if matches!(self.ending, Ending::Stopped | Ending::Failed) {
            return None;
        }
        self.end(Ending::Exited);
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
        if let Some(turn) = &mut self.turn {
            turn.report(Shown::plain(Kind::Working, "working"), (self.clock)());
        }
        self.settle(Kind::Working, "working".into(), false)
    }

    fn fold(&mut self, observation: Observation) -> Option<Status> {
        match observation {
            Observation::Exit { code } => self.exit(code),
            Observation::Stopped if self.ending != Ending::Running => None,
            Observation::Stopped => {
                self.end(Ending::Stopped);
                if self.stop_is_idle {
                    self.settle_stop()
                } else {
                    self.settle(Kind::Done, "stopped".into(), false)
                }
            }
            Observation::Failed(_) if self.ending != Ending::Running => None,
            Observation::Failed(label) => {
                self.end(Ending::Failed);
                self.settle(Kind::Error, label, false)
            }
            Observation::Program { status, blocked } if self.ending == Ending::Running => {
                let folded = self.fold_program(status, blocked);
                self.record = None;
                folded
            }
            Observation::Program { .. } => None,
            Observation::Tick if self.ending == Ending::Running => {
                let now = (self.clock)();
                let stall = self.stall_at().filter(|_| self.deferred.is_none());
                match self.deferred.take_if(|entry| now >= entry.at) {
                    Some(due) => self.follow(due.shown, true),
                    None if stall.is_some_and(|at| now >= at) => {
                        self.settle(Kind::Working, crate::STALLED.into(), false)
                    }
                    None if self.stalled() => None,
                    None => self.settle_turn(Turn::tick),
                }
            }
            Observation::Signal(payload) if self.ending == Ending::Running => {
                self.active_at = (self.clock)();
                self.count_tools(&payload);
                self.deferred
                    .take_if(|entry| entry.shown.kind == Kind::Idle);
                self.settle_turn(|turn, now| turn.hook(&payload, now))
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
            Observation::Screen(lines) if self.ending == Ending::Running && self.turn.is_some() => {
                self.settle_turn(|turn, now| turn.screen(&lines, now))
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
            Observation::Title(title) if self.ending == Ending::Running => {
                self.settle_turn(|turn, now| turn.title(title, now))
            }
            Observation::Resumed(Retained::Turn(work)) => {
                if let Some(turn) = &mut self.turn {
                    turn.resume(work);
                }
                None
            }
            Observation::Restored(status) => {
                self.worked = true;
                self.reported = Some(status.kind);
                if let Some(turn) = &mut self.turn {
                    turn.restore(&status);
                }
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

    fn stall_at(&self) -> Option<i64> {
        self.quiet_since()
            .filter(|_| !self.stalled())
            .map(|at| at + crate::STALL_MS)
    }

    fn quiet_since(&self) -> Option<i64> {
        let working = self
            .status
            .as_ref()
            .filter(|status| status.kind == Kind::Working)?;
        (self.program_reader.is_some() && self.ending == Ending::Running && self.open_tools == 0)
            .then_some(self.active_at.max(working.since))
    }

    fn fold_program(
        &mut self,
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    ) -> Option<Status> {
        let report = Shown::reported(status, blocked);
        if let Some(read) = self.program_reader {
            return self.fold_beside_hooks(read, report, blocked);
        }
        let Some(turn) = &mut self.turn else {
            return self.settle_shown(report, true);
        };
        turn.report(report, (self.clock)());
        let shown = turn.shown();
        self.settle_shown(shown, true)
    }

    fn fold_beside_hooks(
        &mut self,
        read: ProgramReader,
        report: Shown,
        blocked: Option<terminal::BlockedKind>,
    ) -> Option<Status> {
        let kind = report.kind;
        if kind == Kind::NeedsYou && !crate::stop_judge::readable_label(&report.label) {
            self.deferred = None;
            return None;
        }
        let closes = self.turn.as_ref().is_some_and(Turn::closes);
        let before = Before {
            shown: self.status.as_ref().map(|status| status.kind),
            reported: self.reported.filter(|_| !closes),
            worked: self.worked,
            interrupted: self.interrupted,
        };
        match read(&before, report, blocked) {
            ProgramAction::Ignore => {
                self.deferred = None;
                self.reported = Some(kind);
                None
            }
            ProgramAction::Follow(shown) => self.follow(shown, false),
            ProgramAction::Defer(shown, defer_ms) => {
                let now = (self.clock)();
                let at = self
                    .deferred
                    .as_ref()
                    .map_or(now + defer_ms, |entry| entry.at);
                if now >= at {
                    return self.follow(shown, true);
                }
                self.deferred = Some(Deferred { at, shown });
                None
            }
        }
    }

    fn follow(&mut self, shown: Shown, finishing: bool) -> Option<Status> {
        let now = (self.clock)();
        let before = self.reported.replace(shown.kind);
        let still_busy = matches!(before, Some(Kind::Working | Kind::NeedsYou));
        let turn = self.turn.as_mut()?;
        if still_busy && turn.asks_over_work() {
            turn.work_reported(shown, now);
        } else {
            turn.follow(shown, now);
        }
        let shown = turn.shown();
        self.settle_shown(shown, finishing)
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
            retained: self.turn.as_ref().and_then(Turn::work).map(Retained::Turn),
            ended: self.ending != Ending::Running,
            status_source: if self.program_reader.is_some() {
                crate::StatusSource::HooksAndProgram
            } else {
                crate::StatusSource::Program
            },
            next_due: self
                .turn
                .as_ref()
                .and_then(Turn::look_until)
                .or(self.deferred.as_ref().map(|entry| entry.at))
                .or(self.stall_at()),
            needs_snapshot: false,
            quiet_since: self.quiet_since(),
            last_signal: self.program_reader.is_some().then_some(self.active_at),
            unclear: None,
            commands: Arc::default(),
            commands_asked: true,
            reads_screen: self.turn.as_ref().is_some_and(Turn::reads_screen),
            waits: self.turn.as_ref().map(Turn::waits).unwrap_or_default(),
            open_agents: self
                .turn
                .as_ref()
                .map(Turn::open_agents)
                .unwrap_or_default(),
            open_commands: self
                .turn
                .as_ref()
                .map(Turn::open_commands)
                .unwrap_or_default(),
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

pub(crate) fn starting_beside_hooks(
    clock: impl Fn() -> i64 + Send + 'static,
    reader: TurnReader,
    program: ProgramReader,
    shown: Shown,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::new(clock);
    adapter.settle(shown.kind, shown.label.clone(), false);
    adapter.worked = false;
    adapter.program_reader = Some(program);
    adapter.turn = Some(Turn::new(reader, shown));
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

pub(crate) fn starting_reading_turns(
    clock: impl Fn() -> i64 + Send + 'static,
    reader: TurnReader,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ProgramFold::starting(clock);
    adapter.stop_is_idle = reader.stop_is_idle;
    adapter.turn = Some(Turn::new(reader, Shown::plain(Kind::Working, "starting")));
    let view = adapter.view();
    (Box::new(adapter), view)
}
