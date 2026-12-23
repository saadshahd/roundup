//! Agents, the Rail tree and the Claude Code adapter. Owner: agents Builder.

#[cfg(test)]
#[global_allocator]
static ALLOCATOR: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

mod brief;
mod brought;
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
    RemovalKind, RemoveScope, RemovedItem, RenameParams, RunParams, SetModelParams, SetOrderParams,
    SignalOutcome, SignalParams, SpawnParams, StartDoorParams, Stray, StrayEvent, WorktreeState,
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
mod continue_ci;
pub mod lane;
pub use ci_agent::{CiAgent, CiStopSlot, CiStops};
pub use rail::CiLink;
pub(crate) mod agy;
pub(crate) mod codex;
mod convert;
pub mod file_stream;
pub mod guard;
mod hooks;
pub use agy::{
    Authority as AgyAuthority, Rules as AgyRules, Settlement as AgySettlement,
    decision as agy_decision, deny as agy_deny,
};
pub use hooks::cut_payload;
mod id;
mod launch_files;
mod limits;
mod locks;
pub use locks::{LockUse, Locks};
#[cfg_attr(any(test, feature = "test-support"), allow(dead_code))]
mod model_listing;
mod models;
pub(crate) mod opencode;
pub mod placement;
pub mod plugins;
mod pr_checks;
pub use pr_checks::split_response;
mod already_ended;
mod program_fold;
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
mod links;
mod ps_table;
pub mod rewind;
mod scan;
pub use links::LinksModel;
mod stop_judge;
pub use claude_code::{STALL_MS, STALLED};
pub use stop_judge::{StopModel, stop_asks};
pub mod machine_move;
pub mod worktree;

use agent::{Agent, Facts, Fold, Run, Runs, Slot};
use claude_code::{LaunchFacts, Launcher};

/// How a session began, as its adapter reports it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Resume,
    Fork,
    Other,
}

/// What the supervisor reads from one Signal, whatever the vendor: parsed once by the adapter
/// (`claude_code::see`), so nothing outside it probes a payload.
pub(crate) struct Seen<'a> {
    /// The event the Signal names, or `Signal` when it names none.
    pub(crate) name: &'a str,
    /// The prompt a submission carries (empty when it carries none); `None` for any other Signal.
    pub(crate) prompt: Option<&'a str>,
    /// Whether the Signal starts a prompt turn, acknowledging a typed Steer or launch-carried
    /// opening prompt (AY8, AY9).
    pub(crate) turn_start: bool,
    /// Whether the Signal readies a fresh Agent for its first prompt (H12).
    pub(crate) session_start: bool,
    /// A21: the conversation a session start names, accepted only as a UUID.
    pub(crate) conversation: Option<&'a str>,
    /// A22: how a session start says it began.
    pub(crate) source: Option<Source>,
    /// The transcript file the Signal names.
    pub(crate) transcript: Option<std::path::PathBuf>,
}

/// One input an adapter reads about its Agent.
pub enum Observation {
    /// A structured event the Agent's own tooling pushed; for Claude Code, a hook payload.
    Signal(Value),
    /// The window title the Agent's program set.
    Title(String),
    /// The clock reached the time the adapter asked for (see `View::next_due`).
    Tick,
    /// DCL3: the processes under the Agent's program (`root`), or why they could not be read.
    Processes {
        root: u32,
        table: Result<Vec<claude_code::background::Process>, Error>,
    },
    /// Roundup stopped the Agent's program on purpose.
    Stopped,
    /// The Agent's program ended. `None` when it was killed by a signal.
    Exit {
        code: Option<i32>,
    },
    /// PS9.2, AY7: the Status its Terminal's program reports (PS7) and the winning record's
    /// `BlockedKind` when `state=blocked`.
    Program {
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    },
    /// U3566c: the Agent's published finishes, carried across Attempts by its caller.
    Finished(u64),
    /// A21: roundup could not save the Agent's conversation; the Status settles to `error` with
    /// this label and no later Observation changes it.
    Failed(String),
    /// DCL3c: the background work a Daemon reopen kept; the first process snapshot decides what
    /// still runs.
    Resumed(claude_code::background::Retained),
    /// A12a: the Status the Run had before a Daemon reopen; adopted silently, never published.
    Restored(Status),
    /// TS1: a Message reached the Agent's inbox as its next prompt: a turn starts, though the
    /// vendor fires no prompt Signal for it.
    Delivered,
    /// U9571a, U9571b: no Signal followed what the Daemon took for a turn's start (a spawn, or a
    /// Message `Delivered` to an idle prompt), so a Status `starting` or Message-started settles to
    /// `idle`.
    Silent,
    Screen(Vec<String>),
    /// TS1: roundup wrote an Interrupt, so the next idle title ends the turn that has no Stop.
    Interrupted,
    QuietPrompt,
    Order(Option<String>),
    Declared(contracts::Weight),
    /// A7180b: the model read the Stop of `turn` that began at `started` and found it asks
    /// `question`.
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
    /// HU34: the `/` commands and skills of the Agent's own session, which replace the stored list.
    Commands(Vec<contracts::agent::SessionCommand>),
}

/// What one fold of an Observation left: the Status change, if any, and the Agent's state as the
/// supervisor reads it, so no call reaches into the adapter between folds.
pub struct Folded {
    /// The new Status; `None` means no change.
    pub changed: Option<Status>,
    /// A5482c: the fold moved the completed turn's text.
    pub(crate) completion_changed: bool,
    pub(crate) view: View,
}

/// How an Adapter reads status updates: hook Signals alone (PS9.1), hooks plus Terminal program
/// status (AY7), or Terminal program status alone (PS9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusSource {
    Hooks,
    HooksAndProgram,
    /// TS13: hooks, until a started Claude Code shows its empty prompt before any Signal.
    HooksUntilPrompt,
    Program,
}

impl StatusSource {
    /// Hooks alone (`true`) or Terminal program status alone (`false`).
    pub(crate) fn from_hooked(hooked: bool) -> Self {
        if hooked { Self::Hooks } else { Self::Program }
    }

    /// Whether `Shared::observe_program` delivers `Observation::Program` to this Adapter.
    pub(crate) fn reads_program(self) -> bool {
        matches!(
            self,
            Self::HooksAndProgram | Self::HooksUntilPrompt | Self::Program
        )
    }

    #[cfg(test)]
    pub(crate) fn is_hooked(self) -> bool {
        matches!(
            self,
            Self::Hooks | Self::HooksAndProgram | Self::HooksUntilPrompt
        )
    }
}

/// The Agent's state after a fold, vendor-neutral.
#[derive(Clone)]
pub struct View {
    pub(crate) status: Option<Status>,
    /// U3566c
    pub(crate) finished: u64,
    pub(crate) final_text: contracts::agent::FinalTextKind,
    /// The authoritative turn of the current work.
    pub(crate) turn: Option<Box<str>>,
    pub(crate) completed_turn: Option<Box<str>>,
    /// A5482c: completed turn identity, start/end times and final text.
    pub(crate) completed: Option<Arc<(String, i64, i64, String)>>,
    /// DCL5: compactions finished.
    pub(crate) compactions: u64,
    /// DCL3c: background work a reopen keeps.
    pub(crate) retained: Option<claude_code::background::Retained>,
    pub(crate) ended: bool,
    /// PS9.1, PS9.2, AY7: which observations move this Adapter's Status.
    pub(crate) status_source: StatusSource,
    /// When the adapter wants an `Observation::Tick`.
    pub(crate) next_due: Option<i64>,
    /// DCL3: a Stop came, so a process snapshot decides whether work outlives it.
    pub(crate) needs_snapshot: bool,
    /// DCL5: when a working turn with no tool call or background work last showed activity.
    pub(crate) quiet_since: Option<i64>,
    /// A7180b: the last Stop's turn, start and text, until the model has read it.
    pub(crate) unclear: Option<Arc<stop_judge::UnclearStop>>,
    /// HU34: the session's own `/` commands and skills.
    pub(crate) commands: Arc<Vec<contracts::agent::SessionCommand>>,
    /// HU37: the handshake already ran for this session and no push came since.
    pub(crate) commands_asked: bool,
    pub(crate) reads_screen: bool,
}

/// Turns one vendor's program into an Agent's Status. It emits `error`, `needs-you`, `working`,
/// `idle` and `done`, never `blocked`: that Kind is the Daemon's, from Todos and Routes.
pub trait AgentAdapter {
    /// Fold one Observation into the Status and the state read back from it.
    fn observe(&mut self, observation: Observation) -> Folded;
}

type ResumeEffect = Arc<dyn Fn(&str, &str) -> Result<(), RpcError> + Send + Sync>;

type SteerEffect = Arc<dyn Fn(&str) -> Result<(), RpcError> + Send + Sync>;

struct Shared {
    /// Naming, Context and Coordination, supplied once by the Daemon.
    wiring: Arc<dyn Wiring>,
    git: worktree::Git,
    github: github_fold::GithubFold,
    project_dir: PathBuf,
    rail: Mutex<rail::Rail>,
    /// HU14: what a Stop on a CI Agent does, bound by the Daemon.
    ci_stops: CiStopSlot,
    decide: claude_code::DecideSlot,
    /// HU35: the `/` list each CI Agent's runner reported, by node id.
    ci_commands: Mutex<HashMap<String, Vec<contracts::agent::SessionCommand>>>,
    advice: Mutex<HashMap<permission_advice::Key, permission_advice::Verdict>>,
    /// A node is marked `Starting`, and unmarked on failure, in the same Rail critical section
    /// that creates or reserves it, so `agent.stop` never finds a starting node unmarked.
    runs: Mutex<HashMap<AgentId, Agent>>,
    /// A41: removal excludes Door starts until its Rail transaction has committed.
    door_lifecycle: tokio::sync::RwLock<()>,
    bus: Bus,
    terminals: Arc<Terminals>,
    /// Milliseconds since the Unix epoch. Adapters stamp Statuses with it and the watchers time
    /// Ticks by it, so the two never disagree about when a hold ends.
    clock: Clock,
    /// The Daemon's `SHELL`, read once when the store opens.
    shell: String,
    /// The Daemon's `ROUNDUP_MCP` (M2219), read once when the store opens.
    mcp_env: Option<std::ffi::OsString>,
    /// A26b: whether a spawned Agent's first prompt waits for its `roundup` server; a test whose fake
    /// `claude` starts none turns it off.
    channel_wait: bool,
    /// Itself, so a Signal's fold can start H12's first Steer on a task of its own.
    me: Weak<Shared>,
    /// F5: the scan of the Doors' process trees.
    scan: Scan,
    /// H11: how long a Steer waits for its `UserPromptSubmit` Signal.
    steer_bound: Duration,
    /// A7498a: how long a first prompt waits for its receipt after its one Enter.
    receipt_bound: Duration,
    first_prompt_bound: Duration,
    order_pause: Duration,
    /// A7498a: how long a Mode waits to take its first prompt before anything is typed.
    ready_bound: Duration,
    /// U9571a: how long an Agent's first-prompt note may start no turn before the prompt is typed.
    first_note_grace: Duration,
    steer: SteerSettings,
    events: events::State,
    rail_view: rail_view::State,
    posted: spots::Posted,
    drafts: feedback_draft::Drafts,
    ending: ending::State,
    resume_effect: Option<ResumeEffect>,
    /// HU83: the Spare Worktrees a spawn takes.
    spares: spare::Spares,
    /// OC8788a: each Agent's Worktree state, recomputed only when its Worktree changes.
    worktree_holds: worktree_hold::Holds,
}

/// What kills a Terminal's program; real `Terminals` in production, a fake where a test needs a
/// kill that fails without a real process refusing to die.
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

/// How long `kill_or_already_gone` waits for the Terminal's own exit event once the program is
/// reaped, before giving up on it. `kill` sends SIGHUP then, after a ~250ms grace period
/// (the core's own kill), SIGKILL to the program's single pid, never to its
/// process group; a descendant the program backgrounded before dying inherits the slave end of
/// the PTY and, if it also inherited SIGHUP ignored, outlives the signal that was meant to end
/// it, which would otherwise keep this wait from ever ending. Comfortably above that grace period
/// and the reader thread's scheduling delay under load (`a16_a_running_terminal_is_killed_and_removed`'s
/// stress run).
pub const KILL_WAIT_BOUND: Duration = Duration::from_secs(2);

/// How long a Terminal's Claude Code gets to end through its own exit (`claude_code::EXIT_KEY`)
/// before `kill_or_already_gone` kills it. Three presses ended a session in 0.6 to 2.1 s in every
/// state tried; a hung or dialog-blocked Claude Code waits the whole bound, then dies as it did
/// before.
pub const CLEAN_EXIT_BOUND: Duration = Duration::from_secs(5);

/// A22: how long `agent.resume` waits, on the injected clock, for the new Attempt's
/// acknowledging `SessionStart` before it fails with `CONFLICT` and rolls back.
pub const RESUME_ACK_BOUND: Duration = Duration::from_secs(10);

/// A24: how long `rail.startDoor` waits for that acknowledgement. Below A24's 10 000 ms bound on
/// the whole call, which also covers the rollback that follows the wait.
pub const START_DOOR_ACK_BOUND: Duration = Duration::from_secs(8);

type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// What `Shared::apply` leaves to do once its locks are let go: the first prompt to Steer at the
/// first `SessionStart` (H12), and when, on `clock`, the adapter wants its next
/// `Observation::Tick`.
type Applied = (Option<String>, Option<i64>);

/// H11: how long a Steer waits for its `UserPromptSubmit` Signal before `NOT_ACCEPTED`.
pub const STEER_BOUND: Duration = Duration::from_secs(10);

/// A7498a: how long a first prompt waits for its receipt after its one extra Enter, following
/// `STEER_BOUND` without one; apart from `STEER_BOUND` and `START_DOOR_ACK_BOUND`.
pub const RECEIPT_BOUND: Duration = Duration::from_secs(60);

/// U7946a: how long a spawn's first prompt may stay `prepared` before it leaves for `uncertain`
/// with a cause; apart from `STEER_BOUND`.
pub const FIRST_PROMPT_BOUND: Duration = Duration::from_secs(60);

/// R8883a: how many times an instruction's Terminal write may fail, known not to have reached the
/// session, before its delivery is `refused`.
pub const ORDER_RETRIES: u32 = 5;

/// R8883a: the pause between those tries.
pub const ORDER_PAUSE: Duration = Duration::from_secs(2);

/// U9571a: how long an Agent's first-prompt note may start no turn before the prompt is typed.
pub const FIRST_NOTE_GRACE: Duration = Duration::from_secs(5);

/// A7498a: how long a Mode waits to be idle after `SessionStart`, before anything is typed.
pub const MODE_READY_BOUND: Duration = Duration::from_secs(15);

/// H13: how long an Interrupt waits for the title to change before `NOT_ACKED`.
/// `ROUNDUP_INTERRUPT_BOUND_MS` lengthens it for a test on a loaded machine.
pub const INTERRUPT_BOUND: Duration = Duration::from_secs(5);

pub const INTERRUPT_POLL: Duration = Duration::from_millis(250);

/// E6: how long after a start the Channel may stay `pending`. `ROUNDUP_CHANNEL_DEADLINE_MS`
/// shortens it for a test.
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

pub const TYPED_NOTE: &str = "the text was typed";

/// Why a Steer (`Agents::prompt`) did not land (H11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptError {
    /// The Agent is not `idle`, or its last Steer is still waiting to be submitted.
    Busy {
        id: String,
        name: String,
        kind: Kind,
    },
    /// The text was written (or could not be) and no `UserPromptSubmit` Signal followed; the
    /// Terminal's input line keeps it and nothing is sent again.
    NotAccepted {
        id: String,
        name: String,
        typed: bool,
        screen: Vec<String>,
    },
    /// No Agent `id` is running.
    NotFound { id: String, name: String },
    Wait {
        id: String,
        name: String,
        wait: terminal::Wait,
    },
    /// Resolving a Rail name failed; this is not evidence that the Agent is gone.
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

/// B6: keep a refusal before bytes distinct from an effect without completion evidence.
/// F5: how long between two reads of the process table. `ROUNDUP_SCAN_MS` shortens it for a test.
pub const SCAN_INTERVAL: Duration = Duration::from_millis(2000);

/// B6: an accounted first Steer. None of these outcomes authorizes another initial prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstSteerCompletion {
    /// The physical write finished and UserPromptSubmit acknowledged it.
    Submitted,
    /// The prompt was dropped or refused without writing bytes.
    Refused,
    /// The physical effect ended, but submission (or a partial write) is unknown.
    Uncertain,
}

/// `spawn` registers an Agent before its watcher starts, so the watcher always finds it.
const REGISTERED: &str = "a watched Agent is registered";
/// The user's exact Ask preserves command position; ordinary instructions keep H20's lead.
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

/// TS9271: fallback Terminal size when the Project has not yet seen an App `terminal.resize`.
const DEFAULT_TERMINAL_SIZE: (u16, u16) = (80, 24);

pub struct Agents {
    shared: Arc<Shared>,
    dir: PathBuf,
    launcher: Launcher,
    /// FOP5978: the data folder is a Fork's.
    forked: bool,
    /// A setting was changed after the Agents were shared: every call answers an error.
    misconfigured: bool,
}

impl Agents {
    /// TS9271: the Project's last App resize, else [`DEFAULT_TERMINAL_SIZE`].
    pub(crate) fn default_terminal_size(&self) -> (u16, u16) {
        self.shared
            .terminals
            .last_size()
            .map(|size| (size.cols, size.rows))
            .unwrap_or(DEFAULT_TERMINAL_SIZE)
    }

    /// TS9271: caller-supplied Terminal dimensions win; any missing side falls back to the
    /// Project's last App resize, else [`DEFAULT_TERMINAL_SIZE`].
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
mod later;
mod typed;
pub use removal::{Deferred, EndFailure};
pub use typed::RailRead;
mod adoption;
mod changes_reads;
mod ending;
mod events;
mod extension_state;
mod feedback_draft;
pub use feedback_draft::call_input;
mod handoff;
mod tool_git;
pub use handoff::{
    NO_NOTE, NOTE_MAX, QUESTIONS_HEADING, Started, UNREAD_HEADING, missing_note, note_ask, note_cut,
};
mod import_work;
mod jobs;
pub use jobs::{IDLE_END_AFTER, IdleWatch, JobStop, OpenJob};
pub use owners::LostChild;
mod card_asks;
mod clear;
mod model_wiring;
mod offshoot;
mod owners;
mod pin_range;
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
mod spare;
mod spawn;
mod spots;
mod steer;
pub use steer::DOOR_INTERRUPT_LINE;
mod steer_error;
mod steer_wait;
mod stop_handover;
mod terminal_guards;
pub use stop_handover::{StopRead, StopTurn, stop_fields};
mod engines;
mod store;
mod wiring;
mod worktree_hold;
mod worktree_wiring;
pub use spare::RunsSetup;
#[cfg(any(test, feature = "test-support"))]
pub use wiring::Quiet;
pub use wiring::{Delivery, Naming, Wiring};
pub mod ci_loopback;
mod github_fold;

use door::{Scan, scan_interval_from_env};
use ending::{Ending, RailPublication};
pub use events::InboxObserver;
use events::{channel_deadline_from_env, channel_in, interrupt_bound_from_env, watch};
use rail_view::{agent_lock, cut_title, valid_explicit_order};
use registration::{hold, save_signal_conversation};
use resume::{Abandoned, Resumption};
use spawn::{Attach, Launch, Origin};
use worktree_wiring::report_undo;

/// G6: a legacy Worktree record from before ownership proofs; nothing may clean it up.
const UNPROVEN: &str = "unfinished legacy provisioning has no ownership proof";

struct SteerWait {
    /// A7498a: Signals the Run had folded when the write began.
    signals: u64,
    submitted: tokio::sync::oneshot::Sender<()>,
    /// A2698a: the final submit write must finish before local-command Signals count.
    slash_written: Option<Arc<Mutex<bool>>>,
}

struct PromptRecord {
    /// H4612a: fence the new Door's typed Ask and admit it only after H19 readiness.
    attempt: Option<String>,
    revision: Option<String>,
    written: Option<SteerEffect>,
    /// A7498a: a first prompt gets one guarded Enter and a second wait when no receipt came.
    retry_enter: bool,
}

struct SteerSettings {
    before_steer: Option<SteerEffect>,
    /// H13: how long an Interrupt waits for the title to change.
    interrupt_bound: Duration,
}

#[cfg(test)]
use store::tests;

impl Agents {
    /// AMG6: the program the Daemon launches as Claude Code, which the memory guard never ends.
    pub fn claude_program(&self) -> Option<PathBuf> {
        self.launcher.program()
    }

    /// A8666b: woken when any row's Card ask list changes.
    pub fn card_asks_changed(&self) -> Arc<tokio::sync::Notify> {
        self.shared.rail().card_changed()
    }

    /// A8666b: the numbers of the Project's repository that some open Card ask names.
    pub fn open_card_numbers(&self) -> Vec<u32> {
        self.shared
            .rail()
            .open_card_numbers()
            .map(|set| set.into_iter().collect())
            .unwrap_or_default()
    }

    /// A8666b: keep what a round read (`true`: that Issue closed as completed or that PR merged),
    /// and tell the Rail when an answer moved.
    pub fn keep_card_reads(&self, reads: std::collections::BTreeMap<u32, bool>) {
        if self.shared.rail().keep_reads(reads) {
            self.shared.bus.emit(
                contracts::Actor::daemon(),
                contracts::EventData::RailChanged,
            );
        }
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

    /// HU20a: Agent `id`'s saved conversation: its session id and the complete records of the file
    /// the Adapter resumes from; `None` before the Agent's session started.
    pub fn saved_conversation(&self, id: &str) -> Result<Option<(String, Vec<u8>)>, RpcError> {
        let saved = self.shared.rail().conversation(rail::agent_id(id)?)?;
        saved
            .map(|(session, cwd)| {
                let records = self
                    .launcher
                    .record_conversation(Path::new(&cwd), &session)?;
                Ok((session, records))
            })
            .transpose()
    }

    /// HU20a: put `records` where the Adapter looks for session `session` of the Project's folder
    /// `cwd`, for `project.importCommit` to bring in.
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

    /// PS9.2, AY7: Terminal `terminal` now reports `status` (with `blocked` when its winning
    /// record is `blocked`); the Agent running in it takes it when its adapter reads program
    /// status, and no other Agent changes.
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
    /// PS9.2: make Agent `id`'s adapter one with no hook Signal, as a vendor without hooks has.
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

    /// H8790: a Message reached Agent `id`'s inbox, as `inbox_write` reads it, with no socket.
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

    /// X6570b: run `save_owner` for Agent `id`'s Terminal `terminal_id`.
    pub fn save_owner_for_test(&self, id: &str, terminal_id: &str) -> Result<(), RpcError> {
        self.save_owner(id, terminal_id, rpc::socket_path().ok())
    }

    /// U4593 controls observed Status without a vendor, Terminal or wall clock.
    pub fn set_status_for_test(&self, id: &str, status: Status) {
        self.shared
            .rail_view
            .moved
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.shared
            .rail_view
            .statuses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_owned(), status.clone());
        self.shared.bus.emit(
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
