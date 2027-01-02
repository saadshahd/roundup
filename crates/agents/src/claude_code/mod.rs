pub mod background;
mod conversation;
pub mod cut;
mod discovery;
pub mod extras;
pub mod history;
mod holders;
pub use holders::Holder;
mod hook;
pub(crate) use hook::see;
pub(crate) mod decide;
mod group_names;
mod guess;
pub mod inbox;
mod launch;
mod launch_files;
mod launch_lean;
mod models;
pub(crate) mod one_shot;
mod open_waits;
pub(crate) mod overview_cache;
mod placement;
mod printed;
mod profiles;
pub(crate) mod servers;
pub mod start_settings;
pub mod submit;
pub mod toolcall;
pub use decide::{DecideSlot, Decider, Point, Provider, Toggles, log_beside};
pub use group_names::{Call as GroupNamesCall, first_name as first_group_name};
pub use guess::Call as GuessCall;
pub use placement::Call as PlacementCall;
pub use regenerate::{BOUND as REGENERATE_BOUND, Call as RegenerateCall};
pub use stop::Call as StopCall;
pub mod plugins;
mod regenerate;
mod skills;
mod start_context;
pub(crate) mod starting;
mod status_label;
mod stop;
#[cfg(test)]
mod test_access;
mod vendor_list;
mod waiting;

use contracts::agent::FinalTextKind;
use contracts::{Kind, Status};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

use crate::closing::{self, Verdict};
use crate::stop_judge::{self, UnclearStop};
use crate::{AgentAdapter, Folded, Observation, View};

pub(crate) use crate::brief::Role;
pub(crate) use discovery::ImportCandidate;
mod limit;
mod sign_in;
pub use launch::{
    ExtensionSkills, Folders, INTENT_MISSING, Launcher, Request, STATE_EVENTS, settings_marker,
};
pub(crate) use limit::{OPUS, group_of, read_limits};
pub(crate) use models::quota_headroom;
pub use models::{
    LaunchFacts, Lean, Permission, efforts, engines, is_full_id, models, quota_exhausted,
};
use open_waits::{HookReach, Shown, Waits};
pub use profiles::{PROFILES, Profile, SCOUT_TOOLS, SCOUT_TOOLS_NO_MCP, profile};
pub(crate) use sign_in::{INSTALL_URL, SIGN_IN, signed_in};
pub use skills::{BANNED, skill_body, skills};
pub(crate) use start_context::{CONTEXT_START, verbatim_bytes};
pub use start_context::{
    LEAD_IN, hook_context, permission_allow, read_start_context, session_start_context, steer_bytes,
};
use status_label::hook_status;
pub use status_label::transient_cause;
pub use vendor_list::{Listed, Listing, Live};

pub fn programs() -> &'static [&'static str] {
    &["claude"]
}

pub const MARKERS: [&str; 8] = [
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
];

pub const STAR_HOLD: i64 = 200;

pub const SPINNER_HOLD: i64 = 3000;

pub const STALL_MS: i64 = 10 * 60 * 1000;

pub const STALLED: &str = "stalled";

pub const EXIT_KEY: &[u8] = b"\x03";
pub const EXIT_PRESSES: usize = 3;
pub const EXIT_PRESS_GAP: std::time::Duration = std::time::Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Running,
    Exited,
    Stopped,
}

pub struct ClaudeCode {
    completed: Option<Arc<(String, i64, i64, String)>>,
    turn_started: i64,
    completed_turn: Option<Box<str>>,
    status: Option<Status>,
    ending: Ending,
    after_pre_tool_use: bool,
    star_parked_since: Option<i64>,
    spinner_at: Option<i64>,
    clock: Box<dyn Fn() -> i64 + Send>,
    finished: u64,
    hooked: bool,
    final_text: FinalTextKind,
    prompt_id: Option<Box<str>>,
    prompted: bool,
    delivered: bool,
    spun_at: Option<i64>,
    interrupted: bool,
    star_showing: bool,
    repaint_due: bool,
    compacting: bool,
    background: Box<background::Background>,
    open_tools: BTreeSet<String>,
    compactions: u64,
    last_compaction: Option<Box<str>>,
    active_at: i64,
    unclear: Option<Arc<UnclearStop>>,
    commands: Arc<Vec<contracts::agent::SessionCommand>>,
    commands_asked: bool,
    waits: Waits,
    awaiting_prompt: bool,
    pre_question: bool,
    lapsed_start: bool,
    source: waiting::Source,
}

impl ClaudeCode {
    pub fn new(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        Self {
            completed: None,
            turn_started: (clock)(),
            active_at: (clock)(),
            completed_turn: None,
            status: None,
            ending: Ending::Running,
            after_pre_tool_use: false,
            open_tools: BTreeSet::new(),
            star_parked_since: None,
            spinner_at: None,
            clock: Box::new(clock),
            finished: 0,
            hooked: true,
            final_text: FinalTextKind::Unknown,
            prompt_id: None,
            prompted: false,
            delivered: false,
            spun_at: None,
            interrupted: false,
            star_showing: false,
            repaint_due: false,
            compacting: false,
            background: Box::default(),
            compactions: 0,
            last_compaction: None,
            unclear: None,
            commands: Arc::default(),
            commands_asked: false,
            waits: Waits::default(),
            awaiting_prompt: false,
            pre_question: false,
            lapsed_start: false,
            source: waiting::Source::default(),
        }
    }

    #[cfg(feature = "test-support")]
    fn without_hooks(mut self) -> Self {
        self.hooked = false;
        self
    }

    fn set_finished(&mut self, finished: u64) {
        self.finished = finished;
        if let Some(status) = &mut self.status {
            status.finished = finished.to_string();
        }
    }

    fn starting(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        let mut adapter = Self::new(clock);
        adapter.settle(Kind::Working, "starting".into());
        adapter
    }

    fn settle(&mut self, kind: Kind, label: String) -> Option<Status> {
        let finishes = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working && s.label != "starting")
            && matches!(kind, Kind::Idle | Kind::Done);
        self.settle_counting(kind, label, finishes)
    }

    fn open_wait(&mut self) -> Option<(Kind, String)> {
        match self.waits.shown()? {
            Shown::Dialog(opening) => {
                let (kind, label) = hook_status(opening)?;
                let event = opening["hook_event_name"].as_str();
                self.source.raised(event, opening, &label);
                Some((kind, label))
            }
            Shown::ClosingQuestion(label) => {
                self.source.ask(label);
                Some((Kind::NeedsYou, label.to_owned()))
            }
        }
    }

    fn show_the_open_wait(&mut self) -> Option<Status> {
        (self.ending == Ending::Running && self.waits.is_open())
            .then(|| self.settle(Kind::Working, "working".into()))
            .flatten()
    }

    fn settle_counting(&mut self, kind: Kind, label: String, finish: bool) -> Option<Status> {
        let waiting = self.ending == Ending::Running && kind != Kind::NeedsYou;
        let (kind, label) = match waiting.then(|| self.open_wait()).flatten() {
            Some((kind, label)) => {
                if self.shows(kind, &label) {
                    self.source.pending = None;
                    return None;
                }
                (kind, label)
            }
            None => (kind, label),
        };
        if kind == Kind::Idle {
            self.delivered = false;
        }
        if kind == Kind::Working && self.status.as_ref().is_some_and(|s| s.kind == Kind::Idle) {
            self.turn_started = (self.clock)();
        }
        if kind == Kind::Working && self.status.as_ref().is_none_or(|s| s.kind != Kind::Working) {
            self.final_text = FinalTextKind::Unknown;
            if self
                .status
                .as_ref()
                .is_none_or(|s| s.kind != Kind::NeedsYou)
            {
                self.prompt_id = None;
            }
        }
        if kind == Kind::NeedsYou && !stop_judge::readable_label(&label) {
            return None;
        }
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
            waiting: self.source.record(kind),
        };
        if self.status.as_ref() == Some(&next) {
            return None;
        }
        self.finished = finished;
        self.status = Some(next.clone());
        Some(next)
    }

    pub fn tick_at(&self) -> Option<i64> {
        let star = self.star_parked_since.map(|since| since + STAR_HOLD);
        let spinner = self.spinner_at.map(|at| at + SPINNER_HOLD);
        let work =
            (self.ending == Ending::Running && self.background.stopped && self.background.holds())
                .then(|| (self.clock)() + background::POLL_MS);
        let stall = self
            .quiet_since()
            .filter(|_| self.status.as_ref().is_some_and(|s| s.label != STALLED))
            .map(|at| at + STALL_MS);
        star.into_iter()
            .chain(spinner)
            .chain(work)
            .chain(stall)
            .min()
    }

    fn retitle(&mut self, title: &str) -> Option<Status> {
        let kind = self.status.as_ref().map(|status| status.kind);
        let first = title.chars().next()?;
        let mut esc = false;
        let interrupted = self.interrupted;
        let repaint = std::mem::take(&mut self.repaint_due);
        if repaint && first == '✳' && self.prompted && !interrupted {
            return None;
        }
        self.star_showing = first == '✳';
        let answered = matches!(first, '◐' | '◑') && self.waits.answered_by_spinner();
        if first == '✳' {
            self.waits.star();
            self.spinner_at = None;
            esc = std::mem::take(&mut self.interrupted)
                || self
                    .spun_at
                    .take()
                    .is_some_and(|at| (self.clock)() - at < SPINNER_HOLD);
        }
        match first {
            '◐' | '◑' => {
                self.star_parked_since = None;
                self.spun_at = Some((self.clock)());
                if kind == Some(Kind::NeedsYou) && !answered {
                    return None;
                }
                self.interrupted &= !answered;
                self.lapsed_start = false;
                if !self.sheltered() && (kind != Some(Kind::Working) || self.spinner_at.is_some()) {
                    self.spinner_at = Some((self.clock)());
                }
                self.settle(Kind::Working, "working".into())
            }
            '✳' if kind == Some(Kind::Working) && (self.compacting || (self.delivered && !esc)) => {
                None
            }
            '✳' if kind == Some(Kind::Working) && !self.open_tools.is_empty() && !esc => None,
            '✳' if kind == Some(Kind::Working) && self.after_pre_tool_use && !interrupted => {
                let now = (self.clock)();
                self.star_parked_since.get_or_insert(now);
                None
            }
            '✳' if kind == Some(Kind::Working) => {
                self.lapsed_start = self.starting_unsignalled();
                self.settle(Kind::Idle, "idle".into())
            }
            _ => None,
        }
    }

    fn shows(&self, kind: Kind, label: &str) -> bool {
        let status = self.status.as_ref();
        status.is_some_and(|s| s.kind == kind && s.label == label)
    }

    fn sheltered(&self) -> bool {
        self.delivered || self.compacting
    }

    fn tick(&mut self) -> Option<Status> {
        let running = !self.open_tools.is_empty() && self.star_parked_since.is_none();
        if self.waits.is_open() || running {
            return None;
        }
        if self
            .spinner_at
            .is_some_and(|at| (self.clock)() - at >= SPINNER_HOLD)
        {
            self.spinner_at = None;
            return self.settle(Kind::Idle, "idle".into());
        }
        if self
            .star_parked_since
            .is_some_and(|since| (self.clock)() - since >= STAR_HOLD)
        {
            self.star_parked_since = None;
            return self.settle(Kind::Idle, "idle".into());
        }
        let stalled = self
            .quiet_since()
            .is_some_and(|at| (self.clock)() - at >= STALL_MS);
        stalled
            .then(|| self.settle(Kind::Working, STALLED.into()))
            .flatten()
    }

    fn clear_stall(&mut self) -> Option<Status> {
        let stalled = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working && s.label == STALLED);
        stalled
            .then(|| self.settle(Kind::Working, "working".into()))
            .flatten()
    }

    fn signal(&mut self, payload: &Value, completion_changed: &mut bool) -> Option<Status> {
        let event = payload["hook_event_name"].as_str();
        if event == Some("PreCompact")
            && self
                .status
                .as_ref()
                .is_some_and(|s| s.kind == Kind::Working)
        {
            self.compacting = true;
        }
        if event == Some("PostCompact") {
            self.compacting = false;
            let seen = payload.to_string();
            if self.last_compaction.as_deref() != Some(seen.as_str()) {
                self.compactions += 1;
                self.last_compaction = Some(seen.into());
            }
            return None;
        }
        if event == Some("SessionStart") && payload["source"].as_str() == Some("compact") {
            return None;
        }
        if self.awaiting_prompt {
            if event == Some("SessionStart") {
                return None;
            }
            self.awaiting_prompt = false;
        }
        self.background.hook(payload);
        self.track_tool(payload);
        let reach = self.waits.hook(payload);
        let from_helper = !payload["agent_id"].is_null();
        match (reach, event) {
            (HookReach::BehindAWait, _) => None,
            (HookReach::EndsTheLastWait, Some("SubagentStop")) => {
                let resumed = self.settle(Kind::Working, "working".into());
                self.release_hold().or(resumed)
            }
            (HookReach::Passes, Some("SubagentStop")) => self.release_hold(),
            (HookReach::Passes, Some("Interrupt")) if from_helper => None,
            _ => self.turn_signal(payload, completion_changed),
        }
    }

    fn track_tool(&mut self, payload: &Value) {
        let Some(id) = payload["tool_use_id"].as_str() else {
            return;
        };
        match payload["hook_event_name"].as_str() {
            Some("PreToolUse") => {
                self.open_tools.insert(id.to_owned());
            }
            Some("PostToolUse" | "PostToolUseFailure") => {
                self.open_tools.remove(id);
            }
            _ => {}
        }
    }

    fn turn_signal(&mut self, payload: &Value, completion_changed: &mut bool) -> Option<Status> {
        let event = payload["hook_event_name"].as_str();
        if event == Some("UserPromptSubmit") {
            self.background.stopped = false;
            self.turn_started = (self.clock)();
            self.interrupted = false;
            self.star_showing = false;
            self.final_text = FinalTextKind::Unknown;
            self.source.remember_prompt(payload);
        }
        let mut reading = None;
        let mut unseen_start = false;
        if event == Some("Stop") {
            if self.prompt_id.is_none()
                && let Some(prompt) = payload["prompt_id"].as_str()
            {
                self.prompt_id = Some(prompt.into());
                unseen_start = true;
            }
            match (self.prompt_id.as_deref(), payload["prompt_id"].as_str()) {
                (Some(current), Some(incoming)) if current != incoming => return None,
                (Some(_), None) if self.prompted => return None,
                _ => {}
            }
            if let (Some(current), Some(incoming)) =
                (self.prompt_id.as_deref(), payload["prompt_id"].as_str())
                && current == incoming
            {
                self.completed_turn = Some(current.into());
            }
            let next = match (
                self.prompt_id.as_deref(),
                payload["prompt_id"].as_str(),
                payload["last_assistant_message"].as_str(),
            ) {
                (Some(current), Some(incoming), Some(text)) if current == incoming => {
                    if text.is_empty() {
                        FinalTextKind::Empty
                    } else {
                        FinalTextKind::Present
                    }
                }
                _ => FinalTextKind::Unknown,
            };
            if self.final_text != FinalTextKind::Present {
                self.final_text = next;
            }
            reading = payload["last_assistant_message"]
                .as_str()
                .filter(|text| !text.is_empty())
                .map(|text| (text, closing::rules(text)));
            self.unclear = None;
            self.waits.main_thread_closes_with(match &reading {
                Some((_, Verdict::Asks(question))) => Some(stop_judge::label(question)),
                _ => None,
            });
        }
        match event {
            Some("UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure") => {
                self.prompted = true;
            }
            Some("SessionStart" | "Stop") => self.prompted = false,
            Some("StopFailure") if !(std::mem::take(&mut self.prompted) || self.delivered) => {
                return None;
            }
            Some("SessionEnd") if self.prompted && payload["reason"].as_str() == Some("other") => {
                return None;
            }
            _ => {}
        }
        if matches!(
            event,
            Some("UserPromptSubmit" | "Stop" | "StopFailure" | "SessionStart" | "SessionEnd")
        ) {
            self.delivered = false;
            self.compacting = false;
        }
        let main_moves_on = matches!(
            event,
            Some("UserPromptSubmit" | "PreToolUse" | "StopFailure" | "Interrupt")
        );
        if main_moves_on && payload["agent_id"].is_null() {
            self.waits.main_thread_closes_with(None);
            self.unclear = None;
        }
        let (mut kind, mut label) = hook_status(payload)?;
        self.source.raised(event, payload, &label);
        match event {
            Some("Stop") => self.background.stopped = true,
            Some("PreToolUse") => self.background.stopped = false,
            _ => {}
        }
        if matches!(
            event,
            Some(
                "UserPromptSubmit"
                    | "Stop"
                    | "StopFailure"
                    | "SessionStart"
                    | "SessionEnd"
                    | "Interrupt"
            )
        ) {
            self.open_tools.clear();
        }
        let rests_on_work = self.background.stopped && self.background.holds();
        if rests_on_work && kind == Kind::Idle && !self.waits.has_closing_question() {
            (kind, label) = (Kind::Working, self.background.label());
        }
        self.after_pre_tool_use = event == Some("PreToolUse");
        self.star_parked_since = None;
        self.spinner_at = None;
        let changed = if event == Some("Stop") && kind == Kind::Idle {
            self.end_turn(unseen_start)
        } else {
            self.settle(kind, label)
        };
        if event == Some("UserPromptSubmit") {
            self.prompt_id = payload["prompt_id"].as_str().map(Into::into);
        }
        if let Some((text, verdict)) = reading {
            let turn = self.finished.to_string();
            if verdict == Verdict::Unclear {
                self.unclear = Some(Arc::new(UnclearStop {
                    turn: turn.clone(),
                    started: self.turn_started,
                    text: closing::model_input(text).to_owned(),
                    event: event.unwrap_or("Stop").to_owned(),
                    background_work: self.background.holds(),
                }));
            }
            let ended = self
                .completed
                .as_deref()
                .filter(|(finished, started, _, _)| {
                    *finished == turn && *started == self.turn_started
                })
                .map_or_else(|| (self.clock)(), |(_, _, ended, _)| *ended);
            if !self
                .completed
                .as_deref()
                .is_some_and(|(old_turn, started, _, old_text)| {
                    *old_turn == turn && *started == self.turn_started && old_text == text
                })
            {
                self.completed = Some(Arc::new((turn, self.turn_started, ended, text.to_owned())));
                *completion_changed = true;
            }
        }
        changed
    }

    fn quiet_since(&self) -> Option<i64> {
        (self.ending == Ending::Running
            && self
                .status
                .as_ref()
                .is_some_and(|s| s.kind == Kind::Working)
            && !self.after_pre_tool_use
            && self.open_tools.is_empty()
            && !self.background.holds())
        .then_some(self.active_at)
    }

    #[cfg(test)]
    pub(crate) fn background(&self) -> &background::Background {
        &self.background
    }

    fn retained(&self) -> Option<background::Retained> {
        background::Retained::new(&self.background, self.turn_started, &self.waits)
    }

    fn resume_background(&mut self, kept: background::Retained) {
        self.turn_started = kept.turn_started();
        self.waits = kept.waits();
        *self.background = kept.reopen();
    }

    fn observe_processes(
        &mut self,
        root: u32,
        snapshot: Result<&[background::Process], &crate::Error>,
    ) -> Option<Status> {
        if self.ending != Ending::Running {
            return None;
        }
        self.background.observe(root, snapshot);
        if self.waits.is_open() {
            return None;
        }
        if self.background.stopped && self.background.holds() {
            return self.settle(Kind::Working, self.background.label());
        }
        self.release_hold()
    }

    fn release_hold(&mut self) -> Option<Status> {
        let kept = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working);
        if kept
            && self.background.stopped
            && !self.background.holds()
            && self.ending == Ending::Running
        {
            self.background.stopped = false;
            return self.end_turn(false);
        }
        None
    }

    fn delivered(&mut self) -> Option<Status> {
        let at_prompt = self
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.kind, Kind::Idle | Kind::Error))
            || self.waits.is_only_a_closing_question();
        if self.ending != Ending::Running || !at_prompt {
            return None;
        }
        self.waits.close();
        self.prompt_id = None;
        self.delivered = true;
        self.background.stopped = false;
        self.after_pre_tool_use = false;
        self.star_parked_since = None;
        self.spinner_at = None;
        self.spun_at = None;
        self.interrupted = false;
        self.star_showing = false;
        self.unclear = None;
        self.settle(Kind::Working, "working".into())
    }

    fn end_turn(&mut self, unseen_start: bool) -> Option<Status> {
        let finish = unseen_start
            || self
                .status
                .as_ref()
                .is_some_and(|s| s.kind == Kind::Working);
        self.settle_counting(Kind::Idle, "idle".into(), finish)
    }

    fn judged(&mut self, turn: &str, started: i64, question: &str) -> Option<Status> {
        self.unclear
            .take_if(|stop| stop.turn == turn && stop.started == started)?;
        let label = stop_judge::label(&closing::readable(question)?);
        self.waits.main_thread_closes_with(Some(label));
        self.end_turn(false)
    }

    fn exit(&mut self, code: Option<i32>) -> Option<Status> {
        self.star_parked_since = None;
        self.spinner_at = None;
        if self.ending == Ending::Stopped {
            return None;
        }
        self.ending = Ending::Exited;
        match code {
            Some(0) if self.status.as_ref().is_some_and(|s| s.kind == Kind::Done) => None,
            Some(0) => self.settle(Kind::Done, "exited 0".into()),
            Some(code) => self.settle(Kind::Error, format!("exited {code}")),
            None => self.settle(Kind::Error, "exited by signal".into()),
        }
    }

    pub fn refuse_prompt(&mut self) -> Option<Status> {
        if self.ending != Ending::Running {
            return None;
        }
        self.star_parked_since = None;
        self.spinner_at = None;
        self.waits.close();
        self.settle(Kind::Error, "prompt not accepted".into())
    }
}

impl ClaudeCode {
    fn fold(&mut self, observation: Observation) -> (Option<Status>, bool) {
        let mut completion_changed = false;
        let status = match observation {
            Observation::Exit { code } => {
                self.waits.close();
                self.exit(code)
            }
            Observation::Stopped if self.ending != Ending::Running => None,
            Observation::Stopped => {
                self.waits.close();
                self.ending = Ending::Stopped;
                self.star_parked_since = None;
                self.spinner_at = None;
                self.settle_counting(Kind::Done, contracts::agent::STOPPED_LABEL.into(), false)
            }
            Observation::Commands(list) => {
                self.commands = Arc::new(list);
                self.commands_asked = true;
                None
            }
            Observation::Signal(payload) if commands_changed(&payload).is_some() => {
                self.commands = Arc::new(commands_changed(&payload).unwrap_or_default());
                self.commands_asked = false;
                None
            }
            Observation::Program { status, .. }
                if self.hooked
                    && !self.delivered
                    && self.starting_unsignalled()
                    && status.kind == Kind::Idle =>
            {
                self.settle(Kind::Idle, "idle".into())
            }
            Observation::Program { status, .. }
                if self.hooked && self.ending == Ending::Running =>
            {
                let answered = self.waits.answered_by_report(status.kind);
                self.interrupted &= !answered;
                match (answered, status.kind) {
                    (false, _) => None,
                    (true, Kind::Working) => self.settle(Kind::Working, "working".into()),
                    (true, _) => self.settle(Kind::Idle, "idle".into()),
                }
            }
            Observation::Program { .. } if self.hooked => None,
            Observation::Signal(_)
            | Observation::Title(_)
            | Observation::Tick
            | Observation::Processes { .. }
            | Observation::Judged { .. }
            | Observation::Program { .. }
                if self.ending != Ending::Running =>
            {
                None
            }
            Observation::Tick => self.tick(),
            Observation::Processes { root, table } => {
                self.observe_processes(root, table.as_deref())
            }
            Observation::Signal(payload)
                if self.pre_question
                    && payload.get("hook_event_name").and_then(Value::as_str)
                        != Some("UserPromptSubmit") =>
            {
                None
            }
            Observation::Signal(payload) => {
                let answered = self.end_pre_question();
                self.lapsed_start = false;
                self.active_at = (self.clock)();
                let ended = self.clear_stall();
                self.signal(&payload, &mut completion_changed)
                    .or(ended)
                    .or(answered)
            }
            Observation::Title(title) => {
                self.active_at = (self.clock)();
                let ended = self.clear_stall();
                self.retitle(&title).or(ended)
            }
            Observation::Program { .. } if self.waits.is_open() => None,
            Observation::Program { status, .. } => self.settle(status.kind, status.label),
            Observation::Delivered => self.delivered(),
            Observation::Silent
                if self.ending == Ending::Running
                    && self.status.as_ref().is_some_and(|s| {
                        s.kind == Kind::Working && (s.label == "starting" || self.delivered)
                    }) =>
            {
                self.awaiting_prompt = false;
                self.lapsed_start = self.status.as_ref().is_some_and(|s| s.label == "starting");
                self.settle(Kind::Idle, "idle".into())
            }
            Observation::Silent => None,
            Observation::Screen(lines) => self.read_start_screen(&lines),
            Observation::Interrupted => {
                self.delivered = false;
                self.compacting = false;
                self.interrupted = true;
                if self.star_showing {
                    self.star_parked_since = Some((self.clock)() - STAR_HOLD);
                }
                None
            }
            Observation::QuietPrompt => {
                let ends = self
                    .status
                    .as_ref()
                    .is_some_and(|status| match status.kind {
                        Kind::Working => true,
                        Kind::NeedsYou => self.waits.is_only_a_closing_question(),
                        _ => false,
                    });
                if self.interrupted && ends && self.ending == Ending::Running {
                    self.interrupted = false;
                    self.waits.main_thread_closes_with(None);
                    self.settle(Kind::Idle, "idle".into())
                } else {
                    None
                }
            }
            Observation::Finished(finished) => {
                self.set_finished(finished);
                None
            }
            Observation::Judged {
                turn,
                started,
                question,
            } => self.judged(&turn, started, &question),
            Observation::Order(title) => self.source.set_order(title),
            Observation::Declared(weight) => self.source.declare(&mut self.status, weight),
            Observation::Resumed(crate::Retained::Claude(kept)) => {
                self.resume_background(kept);
                None
            }
            Observation::Restored(status) => {
                self.repaint_due = true;
                self.turn_started = status.since;
                self.status = Some(Status {
                    finished: self.finished.to_string(),
                    ..status
                });
                None
            }
            Observation::Resumed(crate::Retained::Turn(_))
            | Observation::ScreenAsked { .. }
            | Observation::Output => None,
        };
        let status = status.or_else(|| self.show_the_open_wait());
        (status, completion_changed)
    }
}

impl ClaudeCode {
    fn view(&self) -> View {
        View {
            status: self.status.clone(),
            finished: self.finished,
            final_text: self.final_text,
            turn: self.prompt_id.clone(),
            completed_turn: self.completed_turn.clone(),
            completed: self.completed.clone(),
            compactions: self.compactions,
            retained: self.retained().map(crate::Retained::Claude),
            ended: self.ending != Ending::Running,
            status_source: if self.starting_unsignalled() {
                crate::StatusSource::HooksUntilPrompt
            } else if self.hooked {
                crate::StatusSource::HooksAndAnswers
            } else {
                crate::StatusSource::Program
            },
            next_due: self.tick_at(),
            needs_snapshot: self.ending == Ending::Running && self.background.stopped,
            quiet_since: self.quiet_since(),
            last_signal: Some(self.active_at),
            unclear: self.unclear.clone(),
            commands: Arc::clone(&self.commands),
            commands_asked: self.commands_asked,
            reads_screen: false,
            waits: self.background.waits(),
            open_agents: Vec::new(),
            open_commands: Vec::new(),
        }
    }
}

fn commands_changed(payload: &Value) -> Option<Vec<contracts::agent::SessionCommand>> {
    if payload["type"] != "system" || payload["subtype"] != "commands_changed" {
        return None;
    }
    serde_json::from_value(payload["commands"].clone()).ok()
}

impl AgentAdapter for ClaudeCode {
    fn observe(&mut self, observation: Observation) -> Folded {
        let (changed, completion_changed) = self.fold(observation);
        Folded {
            changed,
            completion_changed,
            view: self.view(),
        }
    }
}

pub(super) use crate::id::is_uuid;

#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod every_order_tests;
#[cfg(test)]
mod status_tests;
