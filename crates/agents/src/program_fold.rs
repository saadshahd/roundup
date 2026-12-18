//! The fold of an Adapter that is a black-box program: its Kind comes from its Terminal's
//! program status (PS9.2) when its tooling pushes no Signal, else from the Signals its
//! `Reader` reads; either way a Message delivery, and the exit, stop and failed-save folds.

use contracts::agent::FinalTextKind;
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::Value;
use std::sync::Arc;

use crate::{AgentAdapter, Folded, Observation, View};

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Running,
    Exited,
    /// Roundup killed it on purpose, so the exit that follows is not an error.
    Stopped,
    /// A21: roundup could not save the Agent's conversation. Final like `Stopped`.
    Failed,
}

/// What one Signal says the program is doing given its current Kind; `None` when it says nothing
/// new.
pub(crate) type Reader = fn(Option<Kind>, &Value) -> Option<(Kind, String)>;

pub(crate) type ScreenReader = fn(&[String]) -> Option<(Kind, String)>;

/// What a hooked Adapter's program-status reader asks `ProgramFold` to do.
pub(crate) enum ProgramAction {
    /// Leave Status unchanged and clear any deferred transition.
    Ignore,
    /// Move to `(kind, label)` immediately.
    Move(Kind, String),
    /// Defer `(kind, label)` until `defer_ms` elapses without a clearing report or Signal.
    Defer {
        kind: Kind,
        label: String,
        defer_ms: i64,
    },
}

/// What one Terminal program status says given the Agent's current Kind, whether this Attempt has
/// already started working, and `BlockedKind`.
pub(crate) type ProgramReader =
    fn(Option<Kind>, bool, Status, Option<terminal::BlockedKind>) -> ProgramAction;

/// A readable label for a `needs-you` report: its own when it has words, else the word for what the
/// program is blocked on (NY4).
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

fn permission_record(
    status: &Status,
    blocked: Option<terminal::BlockedKind>,
) -> Option<WaitingRecord> {
    if status.kind != Kind::NeedsYou || blocked != Some(terminal::BlockedKind::Permission) {
        return None;
    }
    let line = status
        .label
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty());
    Some(WaitingRecord {
        weight: Weight::Quick,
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
    /// The Adapter's hook Signal reader; `None` for an Adapter whose tooling pushes none.
    reader: Option<Reader>,
    /// Optional filter for Terminal program status alongside hook Signals (AY7, AY12).
    program_reader: Option<ProgramReader>,
    screen_reader: Option<ScreenReader>,
    status: Option<Status>,
    record: Option<WaitingRecord>,
    /// Whether this Attempt has reached `Kind::Working` (or was restored after restart).
    worked: bool,
    interrupted: bool,
    /// Deferred transition waiting for `Observation::Tick` at `deferred.at`.
    deferred: Option<Deferred>,
    model_needs: Option<Status>,
    ending: Ending,
    stop_is_idle: bool,
    /// U3566c: the Agent's published finishes, carried across Attempts by its caller.
    finished: u64,
    clock: Box<dyn Fn() -> i64 + Send>,
}

impl ProgramFold {
    fn new(clock: impl Fn() -> i64 + Send + 'static) -> Self {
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
            clock: Box::new(clock),
        }
    }

    /// An adapter for a program that has just started: working until it says otherwise.
    fn starting(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        let mut adapter = Self::new(clock);
        adapter.settle(Kind::Working, "starting".into(), false);
        adapter
    }

    /// Adopt `kind` and `label`; `since` moves only when the Kind does. A working turn that
    /// reaches `idle` or `done` counts one finish.
    fn settle(&mut self, kind: Kind, label: String, finishing: bool) -> Option<Status> {
        // NY4: every `needs-you` carries a question the user can read, or the Status stays.
        if kind == Kind::NeedsYou && !crate::stop_judge::readable_label(&label) {
            return None;
        }
        self.deferred = None;
        self.model_needs = None;
        // AY20: a hook Signal spooled before the Escape may land after it; only a Kind change ends
        // the interrupted turn.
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

    /// TS1: a Message reaching an `idle` Agent is its next prompt, so its turn starts here.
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
                    return None;
                }
                let entry = self.deferred.take()?;
                self.settle(entry.kind, entry.label, false)
            }
            Observation::Signal(payload) if self.ending == Ending::Running => {
                let current = self.status.as_ref().map(|s| s.kind);
                let (kind, label) = self.reader.and_then(|read| read(current, &payload))?;
                self.settle(kind, label, true)
            }
            Observation::ScreenAsked { from, label }
                if self.ending == Ending::Running
                    && self.status.as_ref().is_some_and(|s| s.kind == from) =>
            {
                let prior = self.status.clone();
                let next = self.settle(Kind::NeedsYou, label, false);
                if next.is_some() {
                    self.model_needs = prior;
                }
                next
            }
            Observation::Screen(lines) if self.ending == Ending::Running => {
                let (kind, label) = self.screen_reader.and_then(|read| read(&lines))?;
                self.settle(kind, label, false)
            }
            Observation::Output if self.ending == Ending::Running => {
                let prior = self.model_needs.take()?;
                self.settle(prior.kind, prior.label, false)
            }
            Observation::Delivered => self.delivered(),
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

    fn fold_program(
        &mut self,
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    ) -> Option<Status> {
        self.record = permission_record(&status, blocked);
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
            next_due: self.deferred.as_ref().map(|entry| entry.at),
            needs_snapshot: false,
            quiet_since: None,
            unclear: None,
            commands: Arc::default(),
            // No session-commands handshake exists to ask for.
            commands_asked: true,
            reads_screen: self.screen_reader.is_some(),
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

/// The spawn seam: the adapter of a program whose hooks push Signals `read` reads, with optional
/// Terminal program status folding `program`, waiting for its first turn, and its first view.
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

/// AY10: as [`hooked`], starting `Working` because the launch already carried an opening prompt.
/// Keeps `worked = false` until the first real turn signal arrives, so AY12's startup auth flash
/// suppression still holds before the vendor finishes booting.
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

/// The spawn seam: the adapter of a program that has just started, and its first view.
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
