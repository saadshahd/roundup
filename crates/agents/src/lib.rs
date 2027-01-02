#[cfg(test)]
#[global_allocator]
static ALLOCATOR: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

mod brief;
mod brought;
mod changes_fill;
mod error;
#[doc(hidden)]
pub mod schema;
pub use brief::{Role, WORKSTREAM_GUIDANCE};
use contracts::agent::Ordinal;
pub use error::Error;
pub use id::AgentId;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use contracts::agent::{
    ChangedFiles, Channel, ChannelEvent, CreateWorkstreamParams, ExtrasAddParams, KeptItem,
    KeptReason, Landed, MoveParams, NodeId, NodeKind, Order, PromptParams, RailNode, Removal,
    RemovalKind, RemovedItem, RenameParams, RunParams, SetOrderParams, SignalOutcome, SignalParams,
    SpawnParams, StartDoorParams, Stray, StrayEvent, WorktreeState,
};
use contracts::project::{Mcp, PrepareParams, ProjectModels, ProjectSettings, Worktrees};
use contracts::terminal::{OpenParams, Opened, SpawnParams as TerminalSpawn};
use contracts::{Actor, ActorKind, EventData, Kind, Status};
use rpc::{Bus, Ctx, Module, OpenError, Reply, RpcError, code};
use serde_json::Value;
use terminal::Terminals;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until};

mod agent;
pub mod ask_holder;
mod asks;
mod auto;
mod auto_route;
mod ci_agent;
pub mod claude_code;
mod closing;
mod continue_ci;
pub mod lane;
pub mod waits;
pub use ci_agent::{CiAgent, CiStopSlot, CiStops};
pub use rail::{CiLink, UNDELIVERED as UNDELIVERED_SQL};
pub(crate) mod agy;
pub mod choose;
pub(crate) mod codex;
mod convert;
pub mod file_stream;
pub mod guard;
pub mod history;
mod hooks;
pub use agy::history::AgyHistory;
pub use agy::{
    Authority as AgyAuthority, Rules as AgyRules, Settlement as AgySettlement,
    decision as agy_decision, deny as agy_deny, permission_payload as agy_permission_payload,
    quota_exhausted as agy_quota_exhausted,
};
pub use hooks::cut_payload;
#[cfg(feature = "test-support")]
pub mod engine_launch;
mod id;
mod launch_files;
#[cfg(feature = "test-support")]
pub use launch_files::set_write_hook;
mod limits;
mod locks;
mod log_tail;
pub use locks::{LockUse, Locks};
mod auto_candidates;
pub mod github_wait;
pub mod keychain;
#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
mod model_listing;
mod models;
pub(crate) mod opencode;
pub mod placement;
pub mod plugins;
mod pr_checks;
pub use pr_checks::split_response;
mod already_ended;
mod core;
mod program_fold;
mod program_turn;
mod reach;
mod screen_ask;
mod unacked;
pub use asks::{Asks, ExtensionModes, ExtensionSlot, with_attestation};
pub use models::mcp_on;
mod name;
pub use name::given as agent_name;
mod order;
mod peer;
mod permission_advice;
#[cfg(feature = "test-support")]
pub use peer::{classifications, parent_lookups};
mod prepared;
mod project_map;
mod queue;
mod rail;
pub use rail::{home_in, is_home_in, maker_in, registered_in};
mod ps_table;
mod scan;
mod servers;
mod sleep;
mod stop_judge;
mod stop_log;
pub use agent::ASLEEP;
pub use claude_code::{STALL_MS, STALLED};
pub use sleep::wait_for_clock;
pub use stop_judge::{StopModel, stop_asks};
pub mod machine_move;
pub mod worktree;

use agent::{Agent, Fold, Run, Runs, Slot};
use claude_code::{LaunchFacts, Launcher};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Resume,
    Fork,
    Other,
}

pub(crate) struct Seen<'a> {
    pub(crate) name: &'a str,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) turn_start: bool,
    pub(crate) session_start: bool,
    pub(crate) conversation: Option<&'a str>,
    pub(crate) source: Option<Source>,
    pub(crate) transcript: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Retained {
    Claude(claude_code::background::Retained),
    Turn(program_turn::TurnWork),
}

pub enum Observation {
    Signal(Value),
    Title(String),
    Tick,
    Processes {
        root: u32,
        table: Result<Vec<claude_code::background::Process>, Error>,
    },
    Stopped,
    Exit {
        code: Option<i32>,
    },
    Program {
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    },
    Finished(u64),
    Resumed(Retained),
    Restored(Status),
    Delivered,
    Silent,
    Screen(Vec<String>),
    Interrupted,
    QuietPrompt,
    Order(Option<String>),
    Declared(contracts::Weight),
    Judged {
        turn: String,
        started: i64,
        question: String,
    },
    ScreenAsked {
        from: Kind,
        label: String,
    },
    Output,
    Commands(Vec<contracts::agent::SessionCommand>),
}

pub struct Folded {
    pub changed: Option<Status>,
    pub(crate) completion_changed: bool,
    pub(crate) view: View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusSource {
    HooksAndProgram,
    HooksUntilPrompt,
    HooksAndAnswers,
    Program,
}

impl StatusSource {
    pub(crate) fn reads_program(self) -> bool {
        matches!(
            self,
            Self::HooksAndProgram | Self::HooksUntilPrompt | Self::HooksAndAnswers | Self::Program
        )
    }

    #[cfg(test)]
    pub(crate) fn is_hooked(self) -> bool {
        matches!(
            self,
            Self::HooksAndProgram | Self::HooksUntilPrompt | Self::HooksAndAnswers
        )
    }
}

#[derive(Clone)]
pub struct View {
    pub(crate) status: Option<Status>,
    pub(crate) finished: u64,
    pub(crate) final_text: contracts::agent::FinalTextKind,
    pub(crate) turn: Option<Box<str>>,
    pub(crate) completed_turn: Option<Box<str>>,
    pub(crate) completed: Option<Arc<(String, i64, i64, String)>>,
    pub(crate) compactions: u64,
    pub(crate) retained: Option<Retained>,
    pub(crate) ended: bool,
    pub(crate) status_source: StatusSource,
    pub(crate) next_due: Option<i64>,
    pub(crate) needs_snapshot: bool,
    pub(crate) quiet_since: Option<i64>,
    pub(crate) last_signal: Option<i64>,
    pub(crate) unclear: Option<Arc<stop_judge::UnclearStop>>,
    pub(crate) commands: Arc<Vec<contracts::agent::SessionCommand>>,
    pub(crate) commands_asked: bool,
    pub(crate) reads_screen: bool,
    pub(crate) waits: Vec<contracts::agent::Wait>,
    pub(crate) open_agents: Vec<program_turn::Subagent>,
    pub(crate) open_commands: Vec<program_turn::LoggedCommand>,
}

pub trait AgentAdapter {
    fn observe(&mut self, observation: Observation) -> Folded;
}

type ResumeEffect = Arc<dyn Fn(&str, &str) -> Result<(), RpcError> + Send + Sync>;

type SteerEffect = Arc<dyn Fn(&str) -> Result<(), RpcError> + Send + Sync>;

struct Shared {
    core: core::Core<()>,
    wiring: Arc<dyn Wiring>,
    git: worktree::Git,
    github: github_fold::GithubFold,
    project_dir: PathBuf,
    rail: Mutex<rail::Rail>,
    ci_stops: CiStopSlot,
    decide: claude_code::DecideSlot,
    ci_commands: Mutex<HashMap<String, Vec<contracts::agent::SessionCommand>>>,
    advice: Mutex<HashMap<permission_advice::Key, permission_advice::Verdict>>,
    runs: Mutex<HashMap<AgentId, Agent>>,
    door_lifecycle: tokio::sync::RwLock<()>,
    bus: Bus,
    terminals: Arc<Terminals>,
    clock: Clock,
    shell: String,
    mcp_env: Option<std::ffi::OsString>,
    channel_wait: bool,
    me: Weak<Shared>,
    scan: Scan,
    steer_bound: Duration,
    receipt_bound: Duration,
    resume_ack_cap: Option<Duration>,
    first_prompt_bound: Duration,
    order_pause: Duration,
    ready_bound: Duration,
    note_repeat: first_prompt::NoteRepeat,
    steer: SteerSettings,
    events: events::State,
    rail_view: rail_view::State,
    drafts: feedback_draft::Drafts,
    ending: ending::State,
    resume_effect: Option<ResumeEffect>,
    spares: spare::Spares,
    worktree_holds: worktree_hold::Holds,
    signals: lane::Ordered,
    owned_reads: lane::Join<Result<contracts::agent::OwnedChanges, RpcError>>,
}

#[async_trait]
trait KillsTerminals: Send + Sync {
    async fn kill(&self, id: &str) -> Result<(), RpcError>;
}

#[async_trait]
impl KillsTerminals for Terminals {
    async fn kill(&self, id: &str) -> Result<(), RpcError> {
        Terminals::kill(self, id).await
    }
}

pub const KILL_WAIT_BOUND: Duration = Duration::from_secs(2);

pub const CLEAN_EXIT_BOUND: Duration = Duration::from_secs(5);

pub const RESUME_ACK_BOUND: Duration = Duration::from_secs(10);

pub const START_DOOR_ACK_BOUND: Duration = Duration::from_secs(8);

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

type Applied = (Option<String>, Option<i64>);

pub const STEER_BOUND: Duration = Duration::from_secs(10);

pub const RECEIPT_BOUND: Duration = Duration::from_secs(60);

pub const FIRST_PROMPT_BOUND: Duration = Duration::from_secs(60);

pub const NOTE_REPEAT_BY: Duration = Duration::from_secs(25);

pub const ORDER_RETRIES: u32 = 5;

pub const ORDER_PAUSE: Duration = Duration::from_secs(2);

pub const MODE_READY_BOUND: Duration = Duration::from_secs(15);

pub const INTERRUPT_BOUND: Duration = Duration::from_secs(5);

pub const INTERRUPT_POLL: Duration = Duration::from_millis(250);

pub const CHANNEL_DEADLINE: Duration = Duration::from_secs(15);

pub use terminal::Wait;

pub const TYPING_QUIET: Duration = Duration::from_secs(3);

pub fn takes_typing(status: &Status) -> bool {
    matches!(status.kind, Kind::Idle | Kind::Error | Kind::Done)
        || stop_asks(status.kind, &status.label)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handover {
    Typed,
    Delivered,
    Unacked(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    Waiting,
    Read,
}

pub const TYPED_NOTE: &str = "the text was typed";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptError {
    Busy {
        id: String,
        name: String,
        kind: Kind,
    },
    NotAccepted {
        id: String,
        name: String,
        typed: bool,
        screen: Vec<String>,
    },
    NotFound {
        id: String,
        name: String,
    },
    Wait {
        id: String,
        name: String,
        wait: terminal::Wait,
    },
    Rail(RpcError),
}

fn last_lines(f: &mut std::fmt::Formatter<'_>, name: &str, screen: &[String]) -> std::fmt::Result {
    if screen.is_empty() {
        return write!(f, "\n{name}'s Terminal shows no text");
    }
    write!(f, "\n{name}'s last Terminal lines:")?;
    screen.iter().try_for_each(|line| write!(f, "\n{line}"))
}

impl std::fmt::Display for PromptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy { name, kind, .. } => write!(f, "{name} is {kind:?}, not idle"),
            Self::NotAccepted {
                name,
                typed,
                screen,
                ..
            } => {
                if *typed {
                    write!(
                        f,
                        "{name} did not accept the prompt; {TYPED_NOTE} and may still be submitted, so read {name}'s Terminal before resending"
                    )?;
                } else {
                    write!(
                        f,
                        "{name} did not accept the prompt; nothing was typed, so a resend is safe"
                    )?;
                }
                last_lines(f, name, screen)
            }
            Self::NotFound { name, .. } => write!(f, "{name} is not running"),
            Self::Wait {
                name,
                wait: terminal::Wait::Draft,
                ..
            } => write!(f, "{name}'s input line may hold the user's text"),
            Self::Wait {
                name,
                wait: terminal::Wait::Quiet(_),
                ..
            } => write!(f, "the user is typing into {name}"),
            Self::Rail(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PromptError {}

impl From<PromptError> for RpcError {
    fn from(error: PromptError) -> Self {
        let message = error.to_string();
        match error {
            PromptError::Busy { .. } | PromptError::Wait { .. } => Self::busy(message),
            PromptError::NotAccepted { .. } => Self::not_accepted(message),
            PromptError::NotFound { .. } => Self::not_found(message),
            PromptError::Rail(error) => error,
        }
    }
}

pub const SCAN_INTERVAL: Duration = Duration::from_millis(10_000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstSteerCompletion {
    Submitted,
    Refused,
    Uncertain,
}

const REGISTERED: &str = "a watched Agent is registered";
#[derive(Clone, Copy)]
pub enum Steer<'a> {
    Instruction(&'a str),
    User(&'a str),
    Message(&'a str),
}
impl<'a, T: AsRef<str> + ?Sized> From<&'a T> for Steer<'a> {
    fn from(text: &'a T) -> Self {
        Self::Instruction(text.as_ref())
    }
}

const DEFAULT_TERMINAL_SIZE: (u16, u16) = (80, 24);

pub struct Agents {
    shared: Arc<Shared>,
    dir: PathBuf,
    launcher: Launcher,
    forked: bool,
    misconfigured: bool,
    choose_gate: choose::Gate,
}

impl Agents {
    pub(crate) fn default_terminal_size(&self) -> (u16, u16) {
        self.shared
            .terminals
            .last_size()
            .map(|size| (size.cols, size.rows))
            .unwrap_or(DEFAULT_TERMINAL_SIZE)
    }

    pub(crate) fn terminal_size(
        &self,
        cols: Option<u16>,
        rows: Option<u16>,
    ) -> Result<(u16, u16), RpcError> {
        let fallback = self.default_terminal_size();
        let size = terminal::window(cols.unwrap_or(fallback.0), rows.unwrap_or(fallback.1))?;
        Ok((size.cols, size.rows))
    }
}

mod dispatch;
mod door;
mod durable;
mod later;
mod project_settings;
mod regenerate;
mod typed;
mod wall_clock;
pub use removal::{Deferred, EndFailure};
pub use typed::RailRead;
mod adoption;
mod changes_reads;
mod ending;
mod events;
mod extension_state;
mod fact_stale;
mod feedback_draft;
pub use feedback_draft::call_input;
mod handoff;
#[cfg(test)]
mod handoff_brief_tests;
mod tool_git;
pub use handoff::{
    Brief, NOTE_MAX, QUESTIONS_HEADING, Started, UNREAD_HEADING, brief_text, note_ask, note_cut,
    switch_prompt,
};
mod import_work;
mod jobs;
mod kept_runs;
pub use jobs::{IdleWatch, JobStop, OpenJob, QUIET_TIMES, QuietTimes, TYPED_RECENTLY};
pub use owners::LostChild;
mod clear;
pub use clear::ClearFacts;
mod model_wiring;
mod offshoot;
mod owners;
mod pin_range;
mod rail_acts;
mod rail_move;
mod rail_view;
mod registration;
mod removal;
mod resume_wait;
mod run_view_reads;
pub use resume_wait::RESUME_BODY;
mod branch_worktree;
mod context_fit;
pub use context_fit::MAX_BODY_BYTES;
mod first_prompt;
mod order_retry;
mod printed_run;
mod provisioning;
mod remote_wiring;
mod resume;
mod resume_fresh;
mod retry_stop;
mod session_commands;
mod shown_status;
mod spare;
mod spawn;
mod spawn_files;
mod spots;
mod steer;
mod steer_error;
mod steer_wait;
mod stop_handover;
mod terminal_guards;
pub use stop_handover::{StopRead, StopTurn, stop_fields, stop_turn};
mod engines;
mod inbox_reach;
mod store;
pub mod tokens;
mod tokens_read;
mod wiring;
mod worktree_hold;
mod worktree_wiring;
pub use spare::RunsSetup;
mod rest;
pub use rest::Rest;
#[cfg(any(test, feature = "test-support"))]
pub use wiring::Quiet;
pub use wiring::{Delivery, Naming, Wiring};
pub mod ci_loopback;
mod github_fold;

use door::{Scan, scan_interval_from_env};
use ending::{Ending, RailPublication};
use events::watch::watch;
pub use events::{InboxObserver, PromptObserver};
use events::{channel_deadline_from_env, channel_in, interrupt_bound_from_env};
pub use first_prompt::StallObserver;
use rail_view::{agent_lock, cut_title, valid_explicit_order};
use registration::{hold, save_late_conversation, save_signal_conversation};
use resume::{Abandoned, Resumption};
use spawn::{Attach, Launch, Origin};
use worktree_wiring::report_undo;

const UNPROVEN: &str = "unfinished legacy provisioning has no ownership proof";

struct SteerWait {
    signals: u64,
    submitted: tokio::sync::oneshot::Sender<()>,
    slash_written: Option<Arc<Mutex<bool>>>,
}

struct PromptRecord {
    attempt: Option<String>,
    revision: Option<String>,
    written: Option<SteerEffect>,
    retry_enter: bool,
}

struct SteerSettings {
    before_steer: Option<SteerEffect>,
    interrupt_bound: Duration,
    read_delay: Duration,
}

#[cfg(test)]
use store::tests;

impl Agents {
    pub async fn group_names(&self, full: &str) -> Result<Vec<String>, String> {
        self.launcher.group_names_call().names(full).await
    }

    pub fn claude_program(&self) -> Option<PathBuf> {
        self.launcher.program()
    }

    pub fn worktree_prs(&self) -> Vec<(String, u64)> {
        self.shared.worktree_prs()
    }

    pub fn keep_pr_needs(
        &self,
        needs: std::collections::BTreeMap<String, (contracts::agent::PrNeed, u32)>,
    ) {
        if self.shared.rail().keep_pr_needs(needs) {
            self.shared.bus.emit(
                contracts::Actor::daemon(),
                contracts::EventData::RailChanged,
            );
        }
    }

    pub async fn saved_conversation(
        &self,
        id: &str,
    ) -> Result<Option<(String, Vec<u8>)>, RpcError> {
        let wire = id.to_owned();
        let saved = self
            .shared
            .on_state(core::here!(), move |state| -> Result<_, RpcError> {
                Ok(state.rail().conversation(rail::agent_id(&wire)?)?)
            })
            .await?;
        saved
            .map(|(session, cwd)| {
                let records = self
                    .launcher
                    .record_conversation(Path::new(&cwd), &session)?;
                Ok((session, records))
            })
            .transpose()
    }

    pub fn place_conversation(
        &self,
        cwd: &Path,
        session: &str,
        records: &[u8],
    ) -> Result<(), RpcError> {
        self.launcher
            .place_conversation(cwd, session, records)
            .map(drop)
    }

    #[must_use]
    pub fn github_wait(&self) -> (Arc<github_wait::GithubWait>, u64) {
        (self.shared.github.wait(), self.shared.now_secs())
    }

    pub fn observe_program_status(
        &self,
        terminal: &str,
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    ) {
        self.shared.observe_program(terminal, status, blocked);
    }
}

#[cfg(feature = "test-support")]
impl Agents {
    #[must_use]
    pub fn with_gh_for_test(self, gh: std::path::PathBuf) -> Self {
        self.configure(|shared| {
            shared.github = github_fold::GithubFold::with_gh(gh, Duration::from_secs(10));
        })
    }

    pub async fn rest_for_test(&self, id: &str) -> Option<Rest> {
        let id = id.to_owned();
        self.shared
            .on_state(core::here!(), move |state| {
                let node = rail::agent_id(&id)
                    .ok()
                    .and_then(|agent| state.rail().node(agent).ok())?;
                let runs = state.runs();
                let agent = runs.agent(&id)?;
                let Slot::Running(run) = &agent.slot else {
                    return None;
                };
                state.shared().rest(&node, run, &agent.facts)
            })
            .await
    }

    pub async fn sleep_from_for_test(&self, id: &str, rest: Rest) -> Result<(), RpcError> {
        self.shared.put_to_sleep(id, rest).await
    }

    async fn until_empty_prompt_for_test(&self, id: &str) -> Result<(), RpcError> {
        let gone = || RpcError::conflict(format!("{id} shows no empty prompt line"));
        let terminal = match self.shared.runs().slot(id) {
            Some(Slot::Running(run)) => run.terminal_id().to_owned(),
            _ => return Err(gone()),
        };
        let mut output = self.shared.terminals.subscribe_output(&terminal)?;
        while !self.shared.at_empty_prompt(&terminal) {
            tokio::time::timeout(Duration::from_secs(10), output.next())
                .await
                .ok()
                .flatten()
                .ok_or_else(gone)?;
        }
        Ok(())
    }

    pub async fn sleep_for_test(&self, id: &str) -> Result<(), RpcError> {
        self.until_empty_prompt_for_test(id).await?;
        let rest = self
            .rest_for_test(id)
            .await
            .ok_or_else(|| RpcError::conflict(format!("{id} is not at rest")))?;
        self.sleep_from_for_test(id, rest).await
    }

    pub async fn listen_for_test(
        &self,
        id: &str,
        read: Arc<Mutex<Vec<String>>>,
    ) -> std::io::Result<()> {
        self.inbox_launcher_on_core(id)
            .await
            .listen_for_test(id, read)
    }

    pub fn drop_hooks_for_test(&self, id: &str) {
        if let Some(Slot::Running(run)) = self.shared.runs().slot_mut(id) {
            let clock = Arc::clone(&self.shared.clock);
            run.replace_fold(claude_code::starting::hookless(move || clock()));
        }
    }

    pub fn program_for_test(&self, id: &str) {
        if let Some(Slot::Running(run)) = self.shared.runs().slot_mut(id) {
            let clock = Arc::clone(&self.shared.clock);
            run.replace_fold(program_fold::starting(move || clock()));
        }
    }

    pub fn decide_slot_for_test(&self) -> claude_code::DecideSlot {
        self.shared.decide.clone()
    }

    pub fn deliver_for_test(&self, id: &str) -> Result<(), RpcError> {
        let attempt = self
            .shared
            .runs()
            .slot(id)
            .map(|slot| slot.attempt().to_string())
            .ok_or_else(|| RpcError::internal("no running Agent"))?;
        self.shared
            .observe(
                contracts::Actor::daemon(),
                id,
                &attempt,
                Observation::Delivered,
            )
            .map(drop)
    }

    pub fn set_status_for_test(&self, id: &str, status: Status) {
        self.shared.rail_view.keep_status(id, Some(status.clone()));
        self.shared.announce(
            Actor::daemon(),
            EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
                end: None,
                ended: false,
                id: id.to_owned(),
                attempt: Ordinal::first(),
                status_revision: Ordinal::first(),
                status,
            })),
        );
    }
}
