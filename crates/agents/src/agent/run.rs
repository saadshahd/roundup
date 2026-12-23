#![deny(clippy::struct_excessive_bools)]

use std::collections::VecDeque;

use contracts::agent::{EndedBy, Ordinal, RunEnd, StatusEvent};
use contracts::{Actor, EventData, Kind, Status};
use rpc::RpcError;
use serde_json::Value;
use tokio::sync::{oneshot, watch};

use super::states::{DoorInterrupt, Naming, Resume, SideChannel};
use crate::models::Adapter;
use crate::{AgentAdapter, Observation, View};
use crate::{Clock, FirstSteerCompletion, SteerWait};

#[allow(clippy::large_enum_variant)]
pub(crate) enum Slot {
    Starting {
        attempt: Ordinal,
        since: i64,
        named: bool,
        branch: Option<String>,
        parked: VecDeque<(Actor, Value)>,
    },
    Resuming {
        mode: contracts::agent::ResumeMode,
        attempt: Ordinal,
        since: i64,
        old: Option<Box<Run>>,
        conversation_id: String,
        fork: bool,
        cwd: String,
        prompt: Option<String>,
        starred: bool,
        terminal_id: Option<String>,
        parked: VecDeque<(Actor, Value)>,
        done: tokio::sync::oneshot::Sender<Result<(), RpcError>>,
    },
    Running(Run),
    ResumeCleanup {
        old: Option<Box<Run>>,
        attempt: Ordinal,
        terminal_id: String,
        pending: bool,
        error: RpcError,
    },
    Closing,
    Gone,
}

impl Slot {
    pub(crate) fn attempt(&self) -> &str {
        match self {
            Self::Starting { attempt, .. }
            | Self::Resuming { attempt, .. }
            | Self::ResumeCleanup { attempt, .. } => attempt.as_str(),
            Self::Running(run) => run.attempt(),
            Self::Closing | Self::Gone => "",
        }
    }

    pub(crate) fn closing(&self) -> bool {
        matches!(self, Self::Closing | Self::ResumeCleanup { .. })
            || matches!(self, Self::Running(run) if run.life.closing())
    }

    pub(crate) fn requested_branch(&self) -> Option<&str> {
        match self {
            Self::Starting { branch, .. } => branch.as_deref(),
            _ => None,
        }
    }

    pub(crate) fn is_starting(&self) -> bool {
        match self {
            Self::Starting { .. } => true,
            Self::Running(run) => run.session_started().is_none(),
            _ => false,
        }
    }

    pub(crate) fn request_start(&mut self, settle: bool, requested: Option<&str>) {
        if settle {
            self.settle_name();
        }
        if let Self::Starting { branch, .. } = self {
            *branch = requested.map(str::to_owned);
        }
    }

    pub(crate) fn settle_name(&mut self) {
        match self {
            Self::Running(run) => {
                run.named = Naming::Settled;
            }
            Self::Starting { named, .. } => *named = true,
            Self::Resuming { .. } | Self::ResumeCleanup { .. } | Self::Closing | Self::Gone => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Life {
    Live,
    Closing { exited: bool },
    Ended,
}

impl Life {
    fn closing(self) -> bool {
        matches!(self, Self::Closing { .. })
    }

    fn ended(self) -> bool {
        matches!(self, Self::Ended | Self::Closing { exited: true })
    }

    fn exit(self) -> Self {
        match self {
            Self::Closing { .. } => Self::Closing { exited: true },
            Self::Live | Self::Ended => Self::Ended,
        }
    }

    fn release(self, ended: bool) -> Self {
        if ended || self.ended() {
            Self::Ended
        } else {
            Self::Live
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    Reserved,
    Written,
    Acknowledged,
    LaunchSent,
}

pub(crate) struct FirstSteer {
    prompt: Option<String>,
    pending: bool,
    completion: Option<watch::Sender<Option<FirstSteerCompletion>>>,
    progress: Option<Progress>,
    lapsed: bool,
    turn_ended: bool,
}

impl FirstSteer {
    fn spawned(prompt: Option<String>) -> Self {
        Self {
            pending: prompt.is_some(),
            completion: prompt.as_ref().map(|_| watch::channel(None).0),
            progress: None,
            lapsed: false,
            turn_ended: false,
            prompt,
        }
    }

    fn resumed(prompt: Option<String>) -> Self {
        Self {
            progress: prompt.as_ref().map(|_| Progress::Reserved),
            ..Self::spawned(prompt)
        }
    }

    fn delivered_at_launch(has_prompt: bool) -> Self {
        Self {
            prompt: None,
            pending: false,
            completion: None,
            lapsed: false,
            turn_ended: false,
            progress: Some(if has_prompt {
                Progress::LaunchSent
            } else {
                Progress::Acknowledged
            }),
        }
    }

    fn reattached() -> Self {
        Self {
            prompt: None,
            pending: false,
            completion: None,
            lapsed: false,
            turn_ended: false,
            progress: Some(Progress::Acknowledged),
        }
    }

    #[cfg(test)]
    fn none() -> Self {
        Self {
            prompt: None,
            pending: false,
            completion: None,
            lapsed: false,
            turn_ended: false,
            progress: None,
        }
    }

    pub(crate) fn pending(&self) -> bool {
        self.pending
    }

    pub(crate) fn settle(&mut self) {
        self.pending = false;
    }

    pub(crate) fn lapse(&mut self) {
        self.pending = false;
        self.lapsed = true;
    }

    pub(crate) fn lapsed(&self) -> bool {
        self.lapsed
    }

    #[cfg(test)]
    pub(crate) fn set_pending(&mut self, pending: bool) {
        self.pending = pending;
    }

    pub(crate) fn completion(&self) -> Option<watch::Sender<Option<FirstSteerCompletion>>> {
        self.completion.clone()
    }

    pub(crate) fn subscribe(&self) -> Option<watch::Receiver<Option<FirstSteerCompletion>>> {
        self.completion.as_ref().map(watch::Sender::subscribe)
    }

    pub(crate) fn awaiting_launch_receipt(&self) -> bool {
        self.progress == Some(Progress::LaunchSent)
    }

    pub(crate) fn acknowledge_launch(&mut self) {
        if self.progress == Some(Progress::LaunchSent) {
            self.progress = Some(Progress::Acknowledged);
        }
    }

    pub(crate) fn awaiting_first_turn(&self) -> bool {
        !self.lapsed
            && !self.turn_ended
            && (self.prompt.is_some()
                || self.pending
                || matches!(
                    self.progress,
                    Some(Progress::Reserved | Progress::Written | Progress::LaunchSent)
                ))
    }

    pub(crate) fn acknowledged(&self) -> bool {
        self.progress == Some(Progress::Acknowledged)
    }

    pub(crate) fn begin_write(&mut self) {
        if self.progress == Some(Progress::Reserved) {
            self.progress = Some(Progress::Written);
        }
    }

    fn acknowledge(&mut self) {
        if self.progress == Some(Progress::Written) {
            self.progress = Some(Progress::Acknowledged);
        }
    }

    fn refuse_unwritten(&mut self) {
        if self.prompt.take().is_some() {
            self.pending = false;
            if let Some(completion) = &self.completion {
                completion.send_replace(Some(FirstSteerCompletion::Refused));
            }
        }
    }
}

struct Launch {
    startup_context: bool,
    yolo: bool,
}

pub(crate) struct Fold {
    adapter: Box<dyn AgentAdapter + Send>,
    view: View,
}

impl Fold {
    pub(crate) fn new((adapter, view): (Box<dyn AgentAdapter + Send>, View)) -> Self {
        Self { adapter, view }
    }

    pub(crate) fn observe(&mut self, observation: Observation) -> (Option<Status>, bool) {
        let folded = self.adapter.observe(observation);
        self.view = folded.view;
        (folded.changed, folded.completion_changed)
    }
}

pub(crate) struct Run {
    launch: Launch,
    input_started: bool,
    resume: Resume,
    attempt: Ordinal,
    status_revision: Ordinal,
    signals: u64,
    titles: u64,
    life: Life,
    fold: Fold,
    first: FirstSteer,
    session_started: Option<tokio::time::Instant>,
    starred: bool,
    steer: Option<SteerWait>,
    interrupt: Option<oneshot::Sender<()>>,
    door_interrupt: DoorInterrupt,
    named: Naming,
    terminal_id: String,
    end_hint: Option<(EndedBy, Option<String>)>,
    relaunching: bool,
    end: Option<RunEnd>,
    cwd: String,
    side_channel: SideChannel,
}

impl Run {
    #[allow(clippy::too_many_arguments)]
    fn new(
        fold: Fold,
        attempt: Ordinal,
        terminal_id: String,
        cwd: String,
        first: FirstSteer,
        input_started: bool,
        startup_context: bool,
        named: bool,
    ) -> Self {
        Self {
            launch: Launch {
                startup_context,
                yolo: false,
            },
            input_started,
            resume: Resume::Fresh,
            attempt,
            status_revision: Ordinal::first(),
            signals: 0,
            titles: 0,
            life: Life::Live,
            fold,
            first,
            session_started: None,
            starred: false,
            steer: None,
            interrupt: None,
            door_interrupt: DoorInterrupt::Absent,
            named: if named { Naming::Settled } else { Naming::Open },
            terminal_id,
            end_hint: None,
            relaunching: false,
            end: None,
            cwd,
            side_channel: SideChannel::Open,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn starting(
        adapter: Adapter,
        clock: Clock,
        attempt: Ordinal,
        terminal_id: String,
        cwd: String,
        prompt: Option<String>,
        startup_context: bool,
        named: bool,
    ) -> Self {
        let has_prompt = prompt.is_some();
        let input_started = has_prompt;
        let first = if adapter.delivers_prompt() {
            FirstSteer::delivered_at_launch(has_prompt)
        } else {
            FirstSteer::spawned(prompt)
        };
        let fold = if has_prompt {
            adapter.starting_prompted(move || clock())
        } else {
            adapter.starting(move || clock())
        };
        Self::new(
            Fold::new(fold),
            attempt,
            terminal_id,
            cwd,
            first,
            input_started,
            startup_context,
            named,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resumed(
        adapter: Adapter,
        clock: Clock,
        yolo: bool,
        attempt: Ordinal,
        terminal_id: String,
        cwd: String,
        prompt: Option<String>,
        continued: bool,
    ) -> Self {
        let has_prompt = prompt.is_some();
        let input_started = has_prompt || continued;
        let first = if adapter.delivers_prompt() {
            FirstSteer::delivered_at_launch(has_prompt)
        } else {
            FirstSteer::resumed(prompt)
        };
        let fold = if has_prompt && adapter.delivers_prompt() {
            adapter.starting_prompted(move || clock())
        } else {
            adapter.starting(move || clock())
        };
        let mut run = Self::new(
            Fold::new(fold),
            attempt,
            terminal_id,
            cwd,
            first,
            input_started,
            true,
            true,
        );
        run.launch.yolo = yolo;
        run
    }

    pub(crate) fn reattached(
        fold: Fold,
        attempt: Ordinal,
        terminal_id: String,
        cwd: String,
        input_started: bool,
    ) -> Self {
        Self::new(
            fold,
            attempt,
            terminal_id,
            cwd,
            FirstSteer::reattached(),
            input_started,
            false,
            true,
        )
    }

    #[cfg(test)]
    pub(crate) fn fixture(clock: Clock, named: bool) -> Self {
        Self::new(
            Fold::new(crate::claude_code::starting::starting(move || clock())),
            Ordinal::parse("1").unwrap(),
            "1".into(),
            "/".into(),
            FirstSteer::none(),
            true,
            true,
            named,
        )
    }

    pub(crate) fn attempt(&self) -> &str {
        self.attempt.as_str()
    }

    pub(crate) fn ordinal(&self) -> &Ordinal {
        &self.attempt
    }

    #[cfg(test)]
    pub(crate) fn relaunch(&mut self, attempt: Ordinal, terminal_id: String) {
        self.attempt = attempt;
        self.terminal_id = terminal_id;
    }

    pub(crate) fn terminal_id(&self) -> &str {
        &self.terminal_id
    }

    pub(crate) fn set_terminal_id(&mut self, terminal_id: String) {
        self.terminal_id = terminal_id;
    }

    pub(crate) fn cwd(&self) -> &str {
        &self.cwd
    }

    pub(crate) fn side_channel_open(&self) -> bool {
        self.side_channel == SideChannel::Open
    }

    pub(crate) fn trip_side_channel(&mut self) {
        self.side_channel = SideChannel::Tripped;
    }

    pub(crate) fn yolo(&self) -> bool {
        self.launch.yolo
    }

    pub(crate) fn startup_context(&self) -> bool {
        self.launch.startup_context
    }

    pub(crate) fn view(&self) -> &View {
        &self.fold.view
    }

    pub(crate) fn observe(&mut self, observation: Observation) -> (Option<Status>, bool) {
        if matches!(observation, Observation::Signal(_)) {
            self.signals += 1;
        }
        if matches!(observation, Observation::Title(_)) {
            self.titles += 1;
        }
        let signalled = matches!(observation, Observation::Exit { code: None });
        match &observation {
            Observation::Stopped => self.note_end(EndedBy::UserStop, None),
            Observation::Failed(label) => self.note_end(EndedBy::Guard, Some(label.clone())),
            _ => {}
        }
        if self.end.is_none() {
            self.end = match &observation {
                Observation::Exit { code } => Some(self.exit_end(*code)),
                Observation::Stopped | Observation::Failed(_) => self.hinted_end(None),
                _ => None,
            };
        }
        let counted = matches!(observation, Observation::Finished(_));
        let finished = self.view().finished;
        let (mut status, completion) = self.fold.observe(observation);
        self.first.turn_ended |= !counted && self.view().finished > finished;
        if signalled && let Some(end) = &self.end {
            let by = match end.ended_by {
                EndedBy::UserStop => "stopped by you",
                EndedBy::Guard if end.cause.is_none() => "ended by the memory guard",
                EndedBy::Guard => "ended by roundup",
                EndedBy::Idle => "ended by idleness",
                EndedBy::AppQuit => "ended by an App quit",
                EndedBy::DaemonRestart => "ended by a Daemon restart",
                EndedBy::AgentExit | EndedBy::HostDied => "not sent by roundup",
            };
            let label = format!("exited by signal: {by}");
            debug_assert!(
                end.ended_by != EndedBy::Idle || label == contracts::agent::IDLE_END_LABEL
            );
            for shown in status.iter_mut().chain(self.fold.view.status.as_mut()) {
                shown.label.clone_from(&label);
            }
        }
        (status, completion)
    }

    pub(crate) fn note_end(&mut self, by: EndedBy, cause: Option<String>) {
        self.end_hint.get_or_insert((by, cause));
    }

    pub(crate) fn note_relaunch(&mut self, relaunching: bool) {
        self.relaunching = relaunching;
    }

    pub(crate) fn relaunching(&self) -> bool {
        self.relaunching
    }

    pub(crate) fn relaunch_status(&self, finished: impl ToString) -> Status {
        let since = self.view().status.as_ref().map_or(0, |status| status.since);
        Status {
            kind: Kind::Working,
            label: "starting".into(),
            since,
            finished: finished.to_string(),
            waiting: None,
        }
    }

    pub(crate) fn end(&self) -> Option<&RunEnd> {
        self.end.as_ref()
    }

    pub(crate) fn end_foreseen(&self) -> bool {
        self.end_hint.is_some() || self.life.closing()
    }

    fn hinted_end(&self, code: Option<i32>) -> Option<RunEnd> {
        let (ended_by, cause) = self.end_hint.clone()?;
        Some(RunEnd {
            ended_by,
            exit_code: code,
            cause,
        })
    }

    fn exit_end(&self, code: Option<i32>) -> RunEnd {
        self.hinted_end(code).unwrap_or(RunEnd {
            ended_by: if code.is_some() {
                EndedBy::AgentExit
            } else {
                EndedBy::HostDied
            },
            exit_code: code,
            cause: None,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn replace_fold(&mut self, spawned: (Box<dyn AgentAdapter + Send>, View)) {
        self.fold = Fold::new(spawned);
    }

    pub(crate) fn first(&self) -> &FirstSteer {
        &self.first
    }

    pub(crate) fn first_mut(&mut self) -> &mut FirstSteer {
        &mut self.first
    }

    pub(crate) fn closing(&self) -> bool {
        self.life.closing()
    }

    pub(crate) fn ended(&self) -> bool {
        self.life.ended()
    }

    pub(crate) fn ended_by(&self) -> Option<EndedBy> {
        self.end
            .as_ref()
            .filter(|_| self.ended())
            .map(|end| end.ended_by)
    }

    pub(crate) fn begin_closing(&mut self) -> bool {
        if self.life.closing() {
            return false;
        }
        self.life = Life::Closing {
            exited: self.life.ended(),
        };
        true
    }

    pub(crate) fn release_closing(&mut self, ended: bool) {
        self.life = self.life.release(ended);
    }

    pub(crate) fn finish_closing(&mut self) {
        self.life = Life::Ended;
    }

    pub(crate) fn exit(&mut self) {
        self.life = self.life.exit();
    }

    pub(crate) fn input_started(&self) -> bool {
        self.input_started
    }

    pub(crate) fn resumed_cold(&self) -> bool {
        self.resume == Resume::Cold
    }

    pub(crate) fn note_resumed_cold(&mut self) {
        if self.resume == Resume::Fresh {
            self.resume = Resume::Cold;
        }
    }

    pub(crate) fn note_prompt_seen(&mut self) {
        self.resume = Resume::Seen;
    }

    pub(crate) fn start_input(&mut self) {
        self.input_started = true;
    }

    pub(crate) fn session_started(&self) -> Option<tokio::time::Instant> {
        self.session_started
    }

    pub(crate) fn note_session_start(&mut self) {
        self.session_started
            .get_or_insert_with(tokio::time::Instant::now);
    }

    pub(crate) fn starred(&self) -> bool {
        self.starred
    }

    pub(crate) fn note_star(&mut self) {
        self.starred = true;
    }

    pub(crate) fn named(&self) -> bool {
        self.named != Naming::Open
    }

    pub(crate) fn claim_name(&mut self) -> bool {
        let open = self.named == Naming::Open;
        self.named = Naming::Settled;
        open
    }

    pub(crate) fn title_pending(&self) -> bool {
        self.named == Naming::TitlePending
    }

    pub(crate) fn set_title_pending(&mut self, pending: bool) {
        self.named = if pending {
            Naming::TitlePending
        } else {
            Naming::Settled
        };
    }

    pub(crate) fn signals(&self) -> u64 {
        self.signals
    }

    pub(crate) fn titles(&self) -> u64 {
        self.titles
    }

    pub(crate) fn steer(&self) -> Option<&SteerWait> {
        self.steer.as_ref()
    }

    pub(crate) fn wait_for_steer(&mut self, wait: SteerWait) {
        self.steer = Some(wait);
    }

    pub(crate) fn take_steer(&mut self) -> Option<SteerWait> {
        self.steer.take()
    }

    pub(crate) fn wait_for_interrupt(&mut self, acked: oneshot::Sender<()>) {
        self.interrupt = Some(acked);
        self.fold.observe(Observation::Interrupted);
    }

    pub(crate) fn interrupt_waiting(&self) -> bool {
        self.interrupt
            .as_ref()
            .is_some_and(|waiting| !waiting.is_closed())
    }

    pub(crate) fn set_door_interrupted(&mut self, on: bool) {
        self.door_interrupt = if on {
            DoorInterrupt::Pending
        } else {
            DoorInterrupt::Absent
        };
    }

    pub(crate) fn door_interrupted(&self) -> bool {
        self.door_interrupt == DoorInterrupt::Pending
    }

    pub(crate) fn take_interrupt(&mut self) -> Option<oneshot::Sender<()>> {
        self.interrupt.take()
    }

    pub(crate) fn submit_steer(&mut self) {
        self.first.acknowledge();
        if let Some(steer) = self.steer.take() {
            let _ = steer.submitted.send(());
        }
    }

    pub(crate) fn finish_waits(&mut self) {
        self.steer = None;
        self.first.refuse_unwritten();
        self.interrupt = None;
    }

    pub(crate) fn release_prompt(&mut self) -> Option<String> {
        let ready = self.session_started.is_some() || self.shows_idle_prompt();
        self.first.prompt.take_if(|_| ready)
    }

    pub(crate) fn answers_launch(&self) -> bool {
        let asks = || {
            self.view()
                .status
                .as_ref()
                .is_some_and(|status| status.kind == Kind::NeedsYou)
        };
        self.first.acknowledged() || self.shows_idle_prompt() || !self.ended() && asks()
    }

    pub(crate) fn shows_idle_prompt(&self) -> bool {
        !self.ended()
            && !self.first.lapsed
            && self
                .view()
                .status
                .as_ref()
                .is_some_and(|status| status.kind == Kind::Idle)
    }

    pub(crate) fn until_first_turn(&self, mut status: Status) -> Status {
        if status.kind == Kind::Idle && !self.ended() && self.first.awaiting_first_turn() {
            status.kind = Kind::Working;
            status.label = "working".into();
        }
        status
    }

    pub(crate) fn status_event(&mut self, id: &str, status: Status) -> Result<EventData, RpcError> {
        let status = self.until_first_turn(status);
        self.status_revision = self
            .status_revision
            .next()
            .ok_or_else(|| RpcError::internal("Status revision exhausted"))?;
        Ok(EventData::AgentStatus(Box::new(StatusEvent {
            ended: self.ended(),
            end: self.end.clone(),
            id: id.to_owned(),
            attempt: self.attempt.clone(),
            status_revision: self.status_revision.clone(),
            status,
        })))
    }

    pub(crate) fn status_revision(&self) -> &Ordinal {
        &self.status_revision
    }
}

#[cfg(test)]
mod b56_tests {
    use super::*;

    fn status(kind: Kind) -> Status {
        Status {
            kind,
            label: "idle".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        }
    }

    fn published(run: &mut Run, kind: Kind) -> Kind {
        match run.status_event("1", status(kind)).unwrap() {
            EventData::AgentStatus(s) => s.status.kind,
            _ => unreachable!(),
        }
    }

    #[test]
    fn b56_an_idle_before_the_first_turn_is_published_as_working() {
        let mut run = Run::fixture(std::sync::Arc::new(|| 0), true);
        *run.first_mut() = FirstSteer::spawned(Some("order".into()));
        assert_eq!(published(&mut run, Kind::Idle), Kind::Working);
        run.first_mut().refuse_unwritten();
        assert_eq!(published(&mut run, Kind::Idle), Kind::Idle);
    }

    #[test]
    fn b56_the_session_start_of_a_prompted_resume_is_not_a_finish() {
        let mut run = Run::resumed(
            Adapter::ClaudeCode,
            std::sync::Arc::new(|| 0),
            false,
            Ordinal::parse("2").unwrap(),
            "1".into(),
            "/".into(),
            Some("go on".into()),
            true,
        );
        let mut read = |event: &str| {
            run.observe(Observation::Signal(
                serde_json::json!({"hook_event_name": event}),
            ));
            let status = run.view().status.clone().unwrap();
            (run.until_first_turn(status).kind, run.view().finished)
        };
        assert_eq!(read("SessionStart"), (Kind::Working, 0));
        assert_eq!(read("UserPromptSubmit"), (Kind::Working, 0));
        assert_eq!(read("Stop"), (Kind::Idle, 1));
    }
}

#[cfg(test)]
mod raq1_tests {
    use super::*;
    use serde_json::json;

    const LINE: &str = "roundup quit and ended your last turn; the user did not interrupt you. Go on with your order.";

    fn resumed(adapter: Adapter, prompt: Option<&str>) -> Run {
        Run::resumed(
            adapter,
            std::sync::Arc::new(|| 0),
            false,
            Ordinal::parse("2").unwrap(),
            "1".into(),
            "/".into(),
            prompt.map(str::to_owned),
            true,
        )
    }

    fn published(run: &mut Run, status: Status) -> Status {
        match run.status_event("1", status).unwrap() {
            EventData::AgentStatus(s) => s.status,
            _ => unreachable!(),
        }
    }

    fn signal(run: &mut Run, event: &str) -> Option<Status> {
        run.observe(Observation::Signal(json!({"hook_event_name": event})))
            .0
    }

    #[test]
    fn raq1_a_reopened_door_takes_its_message_again_without_a_prompted_start() {
        let mut run = resumed(Adapter::ClaudeCode, Some(LINE));
        run.observe(Observation::Finished(3));

        let settled =
            signal(&mut run, "SessionStart").expect("the resumed Door settles at SessionStart");
        assert_eq!(settled.kind, Kind::Idle);
        assert_eq!(published(&mut run, settled).finished, "3");

        signal(&mut run, "UserPromptSubmit");
        let stopped = signal(&mut run, "Stop").expect("the Door's turn ends");
        assert_eq!(stopped.kind, Kind::Idle);
        assert_eq!(stopped.finished, "4");
    }
}
