//! The Claude Code adapter. Hook payloads, the terminal title and the exit status become a Status
//! (ADR 0006); `session`, `hook` and `transcript` are Claude Code's own words, so they must not
//! leak out of this module into public names.

pub mod background;
mod conversation;
pub mod cut;
mod discovery;
pub mod extras;
mod holders;
pub use holders::Holder;
mod hook;
pub(crate) use hook::see;
pub(crate) mod decide;
mod guess;
pub mod inbox;
mod launch;
mod launch_files;
mod launch_lean;
pub(crate) mod links;
mod models;
mod note;
mod one_shot;
pub(crate) mod overview_cache;
mod placement;
mod printed;
mod profiles;
mod rewind;
pub mod start_settings;
pub mod submit;
pub mod toolcall;
pub use decide::{DecideSlot, Decider, Point, Provider, Toggles};
pub use guess::Call as GuessCall;
pub use links::Call as LinksCall;
pub use note::{Call as NoteCall, Parts as NoteParts};
pub use placement::Call as PlacementCall;
pub use stop::Call as StopCall;
pub mod plugins;
mod skills;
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
use std::sync::Arc;

use crate::stop_judge::{self, UnclearStop, Verdict};
use crate::{AgentAdapter, Folded, Observation, View};

use crate::brief::WORKSTREAM_GUIDANCE;
// `profiles.rs` still names it here; its own PR moves that import.
pub(crate) use crate::brief::Role;
pub(crate) use discovery::ImportCandidate;
mod limit;
pub use launch::{
    ExtensionSkills, Folders, INTENT_MISSING, Launcher, Request, STATE_EVENTS, settings_marker,
};
pub(crate) use limit::read_limits;
pub(crate) use models::quota_headroom;
pub use models::{LaunchFacts, Lean, Permission, efforts, engines, models, quota_exhausted};
pub use profiles::{PROFILES, Profile, SCOUT_TOOLS, SCOUT_TOOLS_NO_MCP, profile};
pub use skills::{BANNED, skill_body, skills};
pub use status_label::transient_cause;
use status_label::{Wait, hook_status};
pub use vendor_list::{Listed, Listing, Live};

/// F4, F5: the program names this Adapter's vendor CLI is started by. The shim and the process
/// scan read the names of every Adapter through a function like this one, and write none.
pub fn programs() -> &'static [&'static str] {
    &["claude"]
}

/// Env vars Claude Code sets when the program running it is itself inside a Claude Code run
/// (A15). The Daemon can inherit these from its own environment; every program it starts must
/// not, or it would believe itself nested in that run too. Handed to [`terminal::Terminals`]
/// at `open_with` time, so no other module needs to name them.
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

/// How long a star right after `PreToolUse` waits for its `PermissionRequest`, in milliseconds,
/// measured from the star. Across 9 dialogs the star precedes its `PermissionRequest` by 18-79 ms;
/// 200 ms is about 2.5 times that. Shorter flickers `idle` before a dialog; longer delays the
/// `idle` of an Esc during an auto-allowed tool.
pub const STAR_HOLD: i64 = 200;

/// How long a lone ◐/◑ title keeps an Agent `working` when no Signal backs it, in milliseconds,
/// measured from the latest spinner title. A working Claude Code alternates ◐/◑ about every
/// 0.96 s (largest gap 0.99 s across `spikes/hooks-state/screen*.jsonl`, outside a dialog); 3000 ms
/// is about 3 times that. Claude Code can draw one spinner after `Stop` with no star after it.
pub const SPINNER_HOLD: i64 = 3000;

/// DCL5: how long a working turn may show no activity, with no tool call or background work
/// running, before it is stalled.
pub const STALL_MS: i64 = 10 * 60 * 1000;

/// The label of a stalled turn. Claude Code redraws its spinner about once a second and every
/// hook and title is activity, so ten silent minutes mean the turn is not running: the program
/// sits at its prompt, or is hung. Either way a Message typed to it is taken or queued.
pub const STALLED: &str = "stalled";

/// What Claude Code takes as its own exit: three Ctrl+C presses. A fullscreen session that ends
/// any other way within 10 s of its first frame counts as a failed start, and two failed starts
/// turn fullscreen off for every Claude Code on the machine
/// (code.claude.com/docs/en/fullscreen#fullscreen-renderer-didnt-finish-starting). The first press
/// clears a draft or interrupts a turn, the second arms the exit and the third exits, so three
/// end it from every state (observed on 2.1.302: idle, with a draft, mid-turn). One write of
/// `^C^C` does not end a turn, and `^D^D` does not end a draft. A press lands only once the
/// previous one has been handled, so each waits `EXIT_PRESS_GAP`.
pub const EXIT_KEY: &[u8] = b"\x03";
pub const EXIT_PRESSES: usize = 3;
pub const EXIT_PRESS_GAP: std::time::Duration = std::time::Duration::from_millis(100);

/// How the program's life ended, if it has.
#[derive(Clone, Copy, PartialEq)]
enum Ending {
    Running,
    Exited,
    /// Roundup killed it on purpose, so the exit that follows is not an error.
    Stopped,
    /// A21: roundup could not save the Agent's conversation. Final like `Stopped`: the Exit that
    /// follows (roundup kills the Terminal once this is set) must not overwrite the error.
    Failed,
}

pub struct ClaudeCode {
    /// A5482c: completed turn identity, start/end times and final assistant text.
    completed: Option<Arc<(String, i64, i64, String)>>,
    turn_started: i64,
    completed_turn: Option<Box<str>>,
    status: Option<Status>,
    ending: Ending,
    /// The latest recognised Signal was `PreToolUse`: a dialog may be about to open.
    after_pre_tool_use: bool,
    /// When a star after `PreToolUse` was first seen and not yet resolved.
    star_parked_since: Option<i64>,
    /// The latest ◐/◑ title of a title-working Agent: a spinner gave `working` and no Signal
    /// has come since.
    spinner_at: Option<i64>,
    clock: Box<dyn Fn() -> i64 + Send>,
    /// U3566c: the Agent's published finishes, carried across Attempts by its caller.
    finished: u64,
    /// PS9.1: false only for an Agent whose Kind comes from its Terminal's program status.
    hooked: bool,
    final_text: FinalTextKind,
    /// A new turn without UserPromptSubmit must not inherit an earlier completion.
    /// Native permission resumption continues the same authoritative turn.
    prompt_id: Option<Box<str>>,
    /// U6909a: a `UserPromptSubmit` or tool Signal opened a turn since the last `Stop`,
    /// `StopFailure` or session start. A `StopFailure` outside one ended no turn of the Agent's work.
    prompted: bool,
    /// TS1: a Message started the turn, so no prompt Signal opened it and no title tells its end.
    delivered: bool,
    /// TS5: when the latest ◐/◑ title of a Message-started turn came.
    spun_at: Option<i64>,
    /// H8790: this Daemon wrote an Esc and no title has followed: the next star is its answer.
    interrupted: bool,
    /// The last title was a ✳.
    star_showing: bool,
    /// TS1: between `PreCompact` and `PostCompact` the vendor shows a star with the turn running.
    compacting: bool,
    /// DCL3: work still running after the foreground turn.
    background: Box<background::Background>,
    /// DCL5: compactions the vendor reported finished, and the last one's payload, so a replay of
    /// the same event is not a second compaction.
    compactions: u64,
    last_compaction: Option<Box<str>>,
    /// DCL5: when the vendor last gave a Signal or a title; ticks and process snapshots are not activity.
    active_at: i64,
    /// A7180: the `needs-you` label the last Stop's message earned, kept so a Stop that background
    /// work keeps `working` shows it when the work ends.
    asking: Option<String>,
    /// A7180: the last Stop's turn, start and text while the model reads what the rules could not.
    unclear: Option<Arc<UnclearStop>>,
    /// HU34: the session's own `/` commands and skills; an Observation, never a fourth seam (P4).
    commands: Arc<Vec<contracts::agent::SessionCommand>>,
    /// HU37: the handshake answered or failed, so an empty list is not asked for again.
    commands_asked: bool,
    /// U8030a: the dialog the vendor blocks on, from its opening Signal until its end.
    waiting: Option<Wait>,
    /// B56: the spawn carries a first prompt no Signal has opened yet, so the session start's
    /// `idle` is no finish.
    awaiting_prompt: bool,
    pre_question: bool,
    lapsed_start: bool,
    source: waiting::Source,
}

impl ClaudeCode {
    /// `clock` returns milliseconds since the Unix epoch; it stamps every Status `since`.
    pub fn new(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        Self {
            completed: None,
            turn_started: (clock)(),
            active_at: (clock)(),
            completed_turn: None,
            status: None,
            ending: Ending::Running,
            after_pre_tool_use: false,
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
            compacting: false,
            background: Box::default(),
            compactions: 0,
            last_compaction: None,
            asking: None,
            unclear: None,
            commands: Arc::default(),
            commands_asked: false,
            waiting: None,
            awaiting_prompt: false,
            pre_question: false,
            lapsed_start: false,
            source: waiting::Source::default(),
        }
    }

    #[cfg(feature = "test-support")]
    /// PS9.2: an Agent whose tooling pushes no Signal; its Terminal's program status gives its Kind.
    fn without_hooks(mut self) -> Self {
        self.hooked = false;
        self
    }

    /// Continue the Agent's finish count from an earlier Attempt.
    fn set_finished(&mut self, finished: u64) {
        self.finished = finished;
        if let Some(status) = &mut self.status {
            status.finished = finished.to_string();
        }
    }

    /// An adapter for a program that has just started: working until it says otherwise.
    fn starting(clock: impl Fn() -> i64 + Send + 'static) -> Self {
        let mut adapter = Self::new(clock);
        adapter.settle(Kind::Working, "starting".into());
        adapter
    }

    /// Adopt `kind` and `label`. `since` moves only when the Kind does.
    fn settle(&mut self, kind: Kind, label: String) -> Option<Status> {
        let finishes = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working)
            && matches!(kind, Kind::Idle | Kind::Done);
        self.settle_counting(kind, label, finishes)
    }

    /// `settle`, with the finish count raised first when `finish` holds.
    fn settle_counting(&mut self, kind: Kind, label: String, finish: bool) -> Option<Status> {
        // TS1: an `idle` Agent runs no Message-started turn.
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
        // NY4: every `needs-you` carries a question the user can read, or the Status stays.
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

    /// When the adapter wants an `Observation::Tick`: `STAR_HOLD` after the star it is holding,
    /// or `SPINNER_HOLD` after the latest spinner title of a title-working Agent.
    pub fn tick_at(&self) -> Option<i64> {
        let star = self.star_parked_since.map(|since| since + STAR_HOLD);
        let spinner = self.spinner_at.map(|at| at + SPINNER_HOLD);
        // DCL3: work still running after a Stop is looked at again until it is gone.
        let work =
            (self.ending == Ending::Running && self.background.stopped && self.background.holds())
                .then(|| (self.clock)() + background::POLL_MS);
        // DCL5: a quiet working turn is told as stalled once, when its quiet reaches `STALL_MS`.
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

    /// Claude Code spins ◐/◑ while it works and shows ✳ whenever it is not, a permission dialog
    /// included. A spinner means working, but never ends `needs-you` (a denied dialog resumes the
    /// spinner with no hook). A star means idle only for a working Agent, so it never ends
    /// `needs-you`, `error` or `done`. The one star not read at once follows `PreToolUse`: it may
    /// be the dialog's, which precedes its `PermissionRequest`, so it is parked for `STAR_HOLD`;
    /// reading it as idle would flicker `idle` before `needs-you`. A spinner after that star shows
    /// the tool still running and drops the hold. A spinner that turns an Agent `working` is its
    /// only evidence, so it holds for `SPINNER_HOLD` (A2b); a star or a Signal drops that hold.
    /// TS5: an Esc ends a Message-started turn with no hook and one star within `SPINNER_HOLD` of
    /// the last spinner, which is read as above, outside compaction.
    fn retitle(&mut self, title: &str) -> Option<Status> {
        let kind = self.status.as_ref().map(|status| status.kind);
        let first = title.chars().next()?;
        let mut esc = false;
        let interrupted = self.interrupted;
        self.star_showing = first == '✳';
        if first == '✳' {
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
                if self.delivered {
                    self.spun_at = Some((self.clock)());
                }
                if kind == Some(Kind::NeedsYou) {
                    return None;
                }
                if !self.sheltered() && (kind != Some(Kind::Working) || self.spinner_at.is_some()) {
                    self.spinner_at = Some((self.clock)());
                }
                self.settle(Kind::Working, "working".into())
            }
            '✳' if kind == Some(Kind::Working) && (self.compacting || (self.delivered && !esc)) => {
                None
            }
            '✳' if kind == Some(Kind::Working) && self.after_pre_tool_use && !interrupted => {
                let now = (self.clock)();
                self.star_parked_since.get_or_insert(now);
                None
            }
            '✳' if kind == Some(Kind::Working) => self.settle(Kind::Idle, "idle".into()),
            _ => None,
        }
    }

    /// TS1: only a Stop, an Interrupt or a session start ends the turn: a title is no evidence
    /// (TS5 reads the one star an Esc leaves).
    fn sheltered(&self) -> bool {
        self.delivered || self.compacting
    }

    /// A parked star that no `PermissionRequest` followed was a plain idle, and so is a spinner
    /// title that nothing followed for `SPINNER_HOLD`.
    fn tick(&mut self) -> Option<Status> {
        if self.waiting.is_some() {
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

    /// DCL5: a Signal or title is activity, so it ends a stall the clock told.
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
        // DCL5: only the vendor's completed-compaction event counts; `PreCompact` is a start and
        // usage says nothing.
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
        // TS7: a compaction restarts the vendor's session inside the turn; it is no turn's end.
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
        if let Some(wait) = &self.waiting
            && !wait.ends_with(payload)
        {
            return None;
        }
        if event == Some("SubagentStop") {
            return self.release_hold();
        }
        if event == Some("UserPromptSubmit") {
            self.background.stopped = false;
            self.turn_started = (self.clock)();
            self.interrupted = false;
            self.star_showing = false;
            self.final_text = FinalTextKind::Unknown;
            self.asking = None;
            self.unclear = None;
            self.source.remember_prompt(payload);
        }
        let mut reading = None;
        if event == Some("Stop") {
            // TS2: a Stop of another turn, or one with no identity while a prompt with one runs,
            // is not evidence this turn ended.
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
            // Without matching turn identity, an empty reply is not evidence of this turn.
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
            // A7180: each Stop is read anew, by the rules first.
            reading = payload["last_assistant_message"]
                .as_str()
                .filter(|text| !text.is_empty())
                .map(|text| (text, stop_judge::rules(text)));
            self.asking = match &reading {
                Some((_, Verdict::Asks(question))) => Some(stop_judge::label(question)),
                _ => None,
            };
            self.unclear = None;
        }
        match event {
            Some("UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure") => {
                self.prompted = true;
            }
            Some("SessionStart" | "Stop") => self.prompted = false,
            Some("StopFailure") if !std::mem::take(&mut self.prompted) => return None,
            // TS12: the vendor sends `other` while its program still runs the turn; only a Stop
            // or the process exit ends it.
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
        let (mut kind, mut label) = hook_status(payload)?;
        self.source.raised(event, payload, &label);
        self.waiting = Wait::opened_by(payload);
        // A tool call after a Stop is a turn the Stop did not end: a process read that lands
        // after it must not end that turn (TS8).
        match event {
            Some("Stop") => self.background.stopped = true,
            Some("PreToolUse") => self.background.stopped = false,
            _ => {}
        }
        // DCL3: a Stop while background work runs does not finish the Agent.
        if self.background.stopped && kind == Kind::Idle && self.background.holds() {
            (kind, label) = (Kind::Working, self.background.label());
        }
        self.after_pre_tool_use = event == Some("PreToolUse");
        self.star_parked_since = None;
        self.spinner_at = None;
        let changed = if event == Some("Stop") && kind == Kind::Idle {
            self.end_turn()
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
                    text: stop_judge::model_input(text).to_owned(),
                    event: event.unwrap_or("Stop").to_owned(),
                    background_work: self.background.holds(),
                }));
            }
            // A replayed Stop must not move this turn's boundary past a later Message.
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

    /// DCL5: when the turn last showed activity, if it is working with no foreground tool call or
    /// background work running; the supervisor compares it with its limit. Genuine activity clears it.
    fn quiet_since(&self) -> Option<i64> {
        (self.ending == Ending::Running
            && self
                .status
                .as_ref()
                .is_some_and(|s| s.kind == Kind::Working)
            && !self.after_pre_tool_use
            && !self.background.holds())
        .then_some(self.active_at)
    }

    /// DCL3: the work the Agent still has after a foreground Stop.
    #[cfg(test)]
    pub(crate) fn background(&self) -> &background::Background {
        &self.background
    }

    /// DCL3c: the task facts a Daemon reopen keeps; `None` when no background work is open.
    fn retained(&self) -> Option<background::Retained> {
        background::Retained::new(&self.background, self.turn_started)
    }

    /// DCL3c: adopt the facts `retained` kept across a Daemon reopen; the first process snapshot
    /// then decides what still runs.
    fn resume_background(&mut self, kept: background::Retained) {
        self.turn_started = kept.turn_started();
        *self.background = kept.reopen();
    }

    /// DCL3: reconcile with a process snapshot of the program rooted at `root`. Work found after
    /// a Stop holds Working; work gone releases the hold, so completion lands once.
    fn observe_processes(
        &mut self,
        root: u32,
        snapshot: Result<&[background::Process], &crate::Error>,
    ) -> Option<Status> {
        if self.ending != Ending::Running {
            return None;
        }
        self.background.observe(root, snapshot);
        if self.waiting.is_some() {
            return None;
        }
        if self.background.stopped && self.background.holds() {
            return self.settle(Kind::Working, self.background.label());
        }
        self.release_hold()
    }

    /// The Stop kept Working by background work is over once nothing runs.
    fn release_hold(&mut self) -> Option<Status> {
        // A Stop that kept nothing running already ended the turn; work that starts after it still
        // needs its next read, so only a turn kept running is released.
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
            return self.end_turn();
        }
        None
    }

    /// TS1: a Message reached the inbox. An idle Agent takes it as its next prompt, so its turn
    /// starts here; a working one folds it into the turn it runs.
    fn delivered(&mut self) -> Option<Status> {
        if self.ending != Ending::Running
            || self.status.as_ref().is_none_or(|s| s.kind != Kind::Idle)
        {
            return None;
        }
        self.delivered = true;
        self.background.stopped = false;
        self.after_pre_tool_use = false;
        self.star_parked_since = None;
        self.spinner_at = None;
        self.spun_at = None;
        self.interrupted = false;
        self.star_showing = false;
        self.asking = None;
        self.unclear = None;
        self.settle(Kind::Working, "working".into())
    }

    /// A7180: a turn ends with nothing holding it: `needs-you` when its last message asked the
    /// user, else `idle`. Every path that ends a turn comes here, so each reads it the same way.
    fn end_turn(&mut self) -> Option<Status> {
        let finish = self
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Working);
        match self.asking.clone() {
            Some(label) => {
                self.source.ask(&label);
                self.settle_counting(Kind::NeedsYou, label, finish)
            }
            None => self.settle(Kind::Idle, "idle".into()),
        }
    }

    /// A7180b: the model read the Stop of `turn` that began at `started`, and found it asks
    /// `question`. An answer for a turn the Agent has left is dropped.
    fn judged(&mut self, turn: &str, started: i64, question: &str) -> Option<Status> {
        self.unclear
            .take_if(|stop| stop.turn == turn && stop.started == started)?;
        let label = stop_judge::label(&stop_judge::readable(question)?);
        self.asking = Some(label.clone());
        let idle = self.status.as_ref().is_some_and(|s| s.kind == Kind::Idle);
        if idle {
            self.source.ask(&label);
            return self.settle(Kind::NeedsYou, label);
        }
        None
    }

    fn exit(&mut self, code: Option<i32>) -> Option<Status> {
        self.star_parked_since = None;
        self.spinner_at = None;
        if matches!(self.ending, Ending::Stopped | Ending::Failed) {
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

    /// H12: the first prompt was not accepted. Not final: a Signal that arrives later (the user
    /// submitting the text left in the input line) moves the Status on as usual.
    pub fn refuse_prompt(&mut self) -> Option<Status> {
        if self.ending != Ending::Running {
            return None;
        }
        self.star_parked_since = None;
        self.spinner_at = None;
        self.settle(Kind::Error, "prompt not accepted".into())
    }

    /// A21: roundup itself could not save the Agent's conversation. Final: no later Observation
    /// changes the Status again, the Exit that follows the Terminal being stopped included.
    fn fail(&mut self, label: String) -> Option<Status> {
        if self.ending != Ending::Running {
            return None;
        }
        self.ending = Ending::Failed;
        self.star_parked_since = None;
        self.spinner_at = None;
        self.settle(Kind::Error, label)
    }
}

impl ClaudeCode {
    fn fold(&mut self, observation: Observation) -> (Option<Status>, bool) {
        let mut completion_changed = false;
        let status = match observation {
            Observation::Exit { code } => {
                self.waiting = None;
                self.exit(code)
            }
            Observation::Stopped if self.ending != Ending::Running => None,
            Observation::Stopped => {
                self.waiting = None;
                self.ending = Ending::Stopped;
                self.star_parked_since = None;
                self.spinner_at = None;
                self.settle_counting(Kind::Done, "stopped".into(), false)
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
                if self.hooked && self.starting_unsignalled() && status.kind == Kind::Idle =>
            {
                self.settle(Kind::Idle, "idle".into())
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
            Observation::Program { .. } if self.waiting.is_some() => None,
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
                self.waiting = None;
                self.delivered = false;
                self.compacting = false;
                self.interrupted = true;
                // TS11: an Esc that finds the star already shown brings no later title, so the
                // next Tick reads it as the idle the star meant.
                if self.star_showing {
                    self.star_parked_since = Some((self.clock)() - STAR_HOLD);
                }
                None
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
            Observation::Failed(label) => self.fail(label),
            Observation::Resumed(kept) => {
                self.resume_background(kept);
                None
            }
            Observation::Restored(status) => {
                self.status = Some(Status {
                    finished: self.finished.to_string(),
                    ..status
                });
                None
            }
            Observation::ScreenAsked { .. } | Observation::Output => None,
        };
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
            retained: self.retained(),
            ended: self.ending != Ending::Running,
            status_source: if self.starting_unsignalled() {
                crate::StatusSource::HooksUntilPrompt
            } else {
                crate::StatusSource::from_hooked(self.hooked)
            },
            next_due: self.tick_at(),
            needs_snapshot: self.ending == Ending::Running && self.background.stopped,
            quiet_since: self.quiet_since(),
            unclear: self.unclear.clone(),
            commands: Arc::clone(&self.commands),
            commands_asked: self.commands_asked,
            reads_screen: false,
        }
    }
}

/// HU34: the list a `system`/`commands_changed` push carries, which replaces the stored one.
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

/// E3: mutable Context travels after the work text so A27's name still comes from the work.
pub(crate) const CONTEXT_START: &str = "\n\n<roundup-context>\n";

/// E3: what the `SessionStart` hook prints so Claude Code adds `text` to the model's context: the
/// vendor's own JSON, `hookSpecificOutput.additionalContext`.
pub fn session_start_context(text: &str) -> String {
    hook_context("SessionStart", text)
}

pub fn hook_context(event: &str, text: &str) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": text,
        }
    })
    .to_string()
}

/// A3516b: read the immutable Brief named by the normal Agent's start hook and add it to
/// E3's reply. The path belongs to the hook command, so vendor relaunches keep the delivery.
pub fn read_start_context(stdout: &str) -> Result<String, crate::Error> {
    let Some(path) = std::env::var_os("ROUNDUP_BRIEF_FILE") else {
        return Ok(stdout.to_owned());
    };
    let brief = std::fs::read_to_string(&path).map_err(|source| crate::Error::BriefUnreadable {
        path: path.into(),
        source,
    })?;
    let reply: Value = serde_json::from_str(stdout)?;
    let context = (reply
        .pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str))
    .ok_or(crate::Error::StartContextEmpty)?;
    // P10: only fixed guidance may precede the shared Brief; identity follows its cache prefix.
    let (guidance, context) = match context.strip_suffix(WORKSTREAM_GUIDANCE) {
        Some(context) => (WORKSTREAM_GUIDANCE, context),
        None => ("", context),
    };
    Ok(session_start_context(&format!(
        "{guidance}{brief}\n{context}"
    )))
}

/// H20: typed outside the paste markers, so the model's first user message holds typed text that
/// asks it to act on the pasted block instead of treating the block as bare quoted paste.
pub const LEAD_IN: &str = "Follow this instruction: ";

/// The bytes of a Steer (H11, H20): `LEAD_IN`, then `text` as one bracketed paste, then `\r`, written
/// as `write_submitted` does. A paste followed by a pause submitted 8 of 8 times in the spike and a bare
/// `text\r` failed once, so the paste markers stay. `text` loses its `ESC` bytes, so it cannot
/// close the paste early and type what follows as keys.
pub fn steer_bytes(text: &str) -> Vec<u8> {
    let mut bytes = LEAD_IN.as_bytes().to_vec();
    bytes.extend(verbatim_bytes(&text.replace('\x1b', "")));
    bytes
}

/// A41: retain the first slash of the user's Ask while keeping H11's paste fence.
pub(super) fn verbatim_bytes(text: &str) -> Vec<u8> {
    let mut bytes = b"\x1b[200~".to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~\r");
    bytes
}

pub(super) use crate::id::is_uuid;

#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod status_tests;
