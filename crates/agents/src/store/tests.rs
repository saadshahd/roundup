use crate::agent::Runs;
use crate::{ending, events, rail_view};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use contracts::agent::NodeKind;
use contracts::terminal::TitleEvent;
use contracts::{Actor, EventData, Kind};
use rpc::Bus;
use serde_json::json;
use terminal::Terminals;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::{Clock, KillsTerminals, Observation, Run, Shared, Slot, rail, watch, worktree};

pub(crate) const PATIENCE: Duration = Duration::from_secs(60);
/// Spelled out, not `STAR_HOLD`, so a changed hold fails these tests.
pub(crate) const HOLD: Duration = Duration::from_millis(200);
/// Agent `1`, watched over a stand-in for its Terminal's events, on tokio's clock, which these
/// tests pause.
pub(crate) struct Watched {
    pub(crate) _dir: tempfile::TempDir,
    pub(crate) shared: Arc<Shared>,
    pub(crate) terminal: broadcast::Sender<Arc<EventData>>,
    pub(crate) events: rpc::Live,
    pub(crate) watcher: JoinHandle<()>,
}

impl Watched {
    pub(crate) fn start() -> Self {
        let begun = Instant::now();
        let clock: Clock = Arc::new(move || begun.elapsed().as_millis() as i64);
        let adapter_clock = Arc::clone(&clock);
        let (dir, bus, shared) = shared_over_temp_dir(clock);
        let run = Run::fixture(adapter_clock, false);
        shared.runs().put("1", Slot::Running(run));
        let (terminal, terminal_events) = broadcast::channel(16);
        let events = bus.subscribe();
        let watcher = tokio::spawn(watch(
            Arc::clone(&shared),
            "1".into(),
            contracts::agent::Ordinal::parse("1").unwrap(),
            terminal_events,
        ));
        Self {
            _dir: dir,
            shared,
            terminal,
            events,
            watcher,
        }
    }

    pub(crate) fn named() -> Self {
        let watched = Self::start();
        watched.watcher.abort();
        let db = rusqlite::Connection::open(watched._dir.path().join("agents.db")).unwrap();
        db.execute(
            "INSERT INTO nodes (id,kind,name,ord) VALUES (7013,'agent','sad',0)",
            [],
        )
        .unwrap();
        let run = watched.shared.runs().forget("1").unwrap();
        watched
            .shared
            .runs()
            .insert(crate::id::AgentId::parse("7013").unwrap(), run);
        watched
    }

    /// `named()`'s Agent past `SessionStart` and mid-turn, so a prompt to it is Busy.
    pub(crate) fn working(self) -> Self {
        let payload = json!({"hook_event_name": "UserPromptSubmit"});
        self.shared
            .observe(Actor::daemon(), "7013", "1", Observation::Signal(payload))
            .unwrap();
        self
    }

    pub(crate) fn signal(&self, event: &str) {
        let payload = json!({"hook_event_name": event, "tool_name": "Bash"});
        self.shared
            .observe(Actor::daemon(), "1", "1", Observation::Signal(payload))
            .unwrap();
    }

    pub(crate) fn send(&self, data: EventData) {
        self.terminal.send(Arc::new(data)).unwrap();
    }

    pub(crate) fn star(&self) {
        self.send(EventData::TerminalTitle(TitleEvent {
            id: "1".into(),
            title: "\u{2733} Claude Code".into(),
        }));
    }

    /// The Kind of the next `agent.status`.
    pub(crate) async fn next_kind(&mut self) -> Kind {
        loop {
            let event = tokio::time::timeout(PATIENCE, self.events.recv())
                .await
                .expect("an agent.status in time")
                .unwrap();
            if let EventData::AgentStatus(status) = event.data {
                return status.status.kind;
            }
        }
    }

    /// Whether an `agent.status` is waiting.
    pub(crate) fn has_news(&mut self) -> bool {
        std::iter::from_fn(|| self.events.try_recv().ok())
            .any(|event| matches!(event.data, EventData::AgentStatus(_)))
    }
}
pub(crate) struct FailingKill;

#[async_trait]
impl KillsTerminals for FailingKill {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        Err(rpc::RpcError::internal("the kill failed"))
    }
}

pub(crate) struct FlakyKill(std::sync::atomic::AtomicBool);

#[async_trait]
impl KillsTerminals for FlakyKill {
    async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
        if self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
            Ok(())
        } else {
            Err(rpc::RpcError::internal("the kill failed"))
        }
    }
}

pub(crate) fn owner_agents(shared: Arc<Shared>, dir: &std::path::Path) -> crate::Agents {
    crate::Agents {
        shared,
        dir: dir.to_owned(),
        launcher: crate::Launcher::new("unused", dir.join("claude.json"), dir.join("rup"), None),
        forked: false,
        misconfigured: false,
        choose_gate: Default::default(),
    }
}

/// A `Shared` wired to a fresh temp-dir Rail and Terminals, paired with the `Bus` it was built
/// from so a caller can subscribe to the same events.
pub(crate) fn shared_over_temp_dir(clock: Clock) -> (tempfile::TempDir, Bus, Arc<Shared>) {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
    let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
    let shared = Arc::new(Shared {
        core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
        github: crate::github_fold::GithubFold::default(),
        git: worktree::Git::from_env(),
        project_dir: dir.path().to_owned(),
        rail: Mutex::new(rail),
        runs: Mutex::new(HashMap::new()),
        door_lifecycle: tokio::sync::RwLock::new(()),
        bus: bus.clone(),
        ci_stops: Default::default(),
        decide: Default::default(),
        ci_commands: Default::default(),
        advice: Default::default(),
        ending: ending::State {
            kill: Arc::clone(&terminals) as Arc<dyn crate::KillsTerminals>,
            lost: Default::default(),
            continuing: Default::default(),
            terminals_known: Default::default(),
            launch_stops: Default::default(),
        },
        terminals,
        clock,
        shell: "/bin/sh".into(),
        mcp_env: None,
        channel_wait: true,
        drafts: Default::default(),
        rail_view: rail_view::State::new(
            0,
            dir.path().to_owned(),
            crate::Launcher::new(
                "claude",
                dir.path().join("claude.json"),
                dir.path().join("rup"),
                None,
            ),
            rail::Rail::open_reader(&dir.path().join("agents.db")).unwrap(),
        ),
        me: std::sync::Weak::new(),
        resume_effect: None,
        spares: Default::default(),
        worktree_holds: Default::default(),
        signals: Default::default(),
        owned_reads: Default::default(),
        steer_bound: crate::STEER_BOUND,
        receipt_bound: crate::RECEIPT_BOUND,
        resume_ack_cap: None,
        first_prompt_bound: crate::FIRST_PROMPT_BOUND,
        order_pause: crate::ORDER_PAUSE,
        ready_bound: crate::MODE_READY_BOUND,
        note_repeat: crate::first_prompt::NOTE_REPEAT,
        steer: crate::SteerSettings {
            before_steer: None,
            interrupt_bound: crate::INTERRUPT_BOUND,
        },
        events: events::State::new(crate::CHANNEL_DEADLINE, Arc::new(crate::stop_judge::Absent)),
        scan: crate::Scan::new(crate::SCAN_INTERVAL),
        wiring: crate::Quiet::default().shared(),
    });
    (dir, bus, shared)
}

/// MC83: Agents routes an Agent's inbox to its Machine, and a local Agent's to this Mac.
#[tokio::test]
async fn mc83_agents_reaches_a_machine_agents_inbox_on_its_machine() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
    let launcher = crate::Launcher::new(
        "claude",
        dir.path().join("claude.json"),
        dir.path().join("rup"),
        None,
    );
    let agents = crate::Agents::open_with(
        dir.path(),
        bus,
        terminals,
        launcher,
        worktree::Git::from_env(),
        crate::Quiet::default().shared(),
    )
    .unwrap();
    let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
    db.execute(
        "INSERT INTO nodes (id,kind,name,ord,machine) VALUES (31,'agent','far',0,'m')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO nodes (id,kind,name,ord) VALUES (32,'agent','near',1)",
        [],
    )
    .unwrap();
    assert!(matches!(
        agents.inbox_launcher_on_core("31").await,
        std::borrow::Cow::Owned(_)
    ));
    assert!(matches!(
        agents.inbox_launcher_on_core("32").await,
        std::borrow::Cow::Borrowed(_)
    ));
}

/// Fail real Rail writes immediately; SQLite lock waiting is not the behavior under test.
pub(crate) fn refuse_rail_writes(dir: &std::path::Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(dir.join("agents.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_write BEFORE UPDATE ON nodes BEGIN SELECT RAISE(ABORT,'write refused'); END;").unwrap();
    db
}

/// `Shared` wired like `shared_over_temp_dir`, but every kill fails.
pub(crate) fn shared_with_a_failing_kill() -> (tempfile::TempDir, Arc<Shared>) {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
    let shared = Arc::new(Shared {
        core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
        github: crate::github_fold::GithubFold::default(),
        git: worktree::Git::from_env(),
        project_dir: dir.path().to_owned(),
        rail: Mutex::new(rail),
        runs: Mutex::new(HashMap::new()),
        door_lifecycle: tokio::sync::RwLock::new(()),
        bus: bus.clone(),
        terminals: Arc::new(Terminals::open(dir.path(), bus).unwrap()),
        ci_stops: Default::default(),
        decide: Default::default(),
        ci_commands: Default::default(),
        advice: Default::default(),
        ending: ending::State {
            kill: Arc::new(FailingKill),
            lost: Default::default(),
            continuing: Default::default(),
            terminals_known: Default::default(),
            launch_stops: Default::default(),
        },
        clock: Arc::new(|| 0),
        shell: "/bin/sh".into(),
        mcp_env: None,
        channel_wait: true,
        drafts: Default::default(),
        rail_view: rail_view::State::new(
            0,
            dir.path().to_owned(),
            crate::Launcher::new(
                "claude",
                dir.path().join("claude.json"),
                dir.path().join("rup"),
                None,
            ),
            rail::Rail::open_reader(&dir.path().join("agents.db")).unwrap(),
        ),
        me: std::sync::Weak::new(),
        resume_effect: None,
        spares: Default::default(),
        worktree_holds: Default::default(),
        signals: Default::default(),
        owned_reads: Default::default(),
        steer_bound: crate::STEER_BOUND,
        receipt_bound: crate::RECEIPT_BOUND,
        resume_ack_cap: None,
        first_prompt_bound: crate::FIRST_PROMPT_BOUND,
        order_pause: crate::ORDER_PAUSE,
        ready_bound: crate::MODE_READY_BOUND,
        note_repeat: crate::first_prompt::NOTE_REPEAT,
        steer: crate::SteerSettings {
            before_steer: None,
            interrupt_bound: crate::INTERRUPT_BOUND,
        },
        events: events::State::new(crate::CHANNEL_DEADLINE, Arc::new(crate::stop_judge::Absent)),
        scan: crate::Scan::new(crate::SCAN_INTERVAL),
        wiring: crate::Quiet::default().shared(),
    });
    (dir, shared)
}

/// A Running Agent node, with no watcher: the tests here drive `stop`/`remove` directly, so
/// nothing reaps its Terminal's events.
pub(crate) fn running_agent(shared: &Shared, parent: Option<&str>) -> String {
    let id = shared
        .rail()
        .insert(NodeKind::Agent, "a", parent, Some("1"))
        .unwrap()
        .base
        .id;
    shared
        .runs()
        .put(&id, Slot::Running(Run::fixture(Arc::new(|| 0), true)));
    id
}

pub(crate) fn with_git(shared: Arc<Shared>, git: worktree::Git) -> Arc<Shared> {
    let Ok(mut shared) = Arc::try_unwrap(shared) else {
        panic!("a second holder of Shared");
    };
    shared.git = git;
    Arc::new_cyclic(|me| {
        shared.me = me.clone();
        shared
    })
}

/// `shared`, with the stop judge's model replaced and the handle a spawned judge needs to fold
/// its answer back in. The caller holds the only `Arc`.
pub(crate) fn with_stop_model(
    shared: Arc<Shared>,
    model: impl crate::StopModel + 'static,
) -> Arc<Shared> {
    let Ok(mut shared) = Arc::try_unwrap(shared) else {
        panic!("a second holder of Shared");
    };
    shared.events.stop_model = Arc::new(model);
    Arc::new_cyclic(|me| {
        shared.me = me.clone();
        shared
    })
}

/// A plain Agent node with a Terminal, with no watcher, for a test that drives `remove` directly.
pub(crate) fn terminal_node(shared: &Shared, parent: Option<&str>) -> String {
    shared
        .rail()
        .insert(NodeKind::Agent, "t", parent, Some("1"))
        .unwrap()
        .base
        .id
}

/// `Shared` wired like `shared_with_a_failing_kill`, but its kill succeeds from the second
/// call on, so a retried `remove` can succeed.
pub(crate) fn shared_with_a_flaky_kill() -> (tempfile::TempDir, Arc<Shared>) {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
    let shared = Arc::new(Shared {
        core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
        github: crate::github_fold::GithubFold::default(),
        git: worktree::Git::from_env(),
        project_dir: dir.path().to_owned(),
        rail: Mutex::new(rail),
        runs: Mutex::new(HashMap::new()),
        door_lifecycle: tokio::sync::RwLock::new(()),
        bus: bus.clone(),
        terminals: Arc::new(Terminals::open(dir.path(), bus).unwrap()),
        ci_stops: Default::default(),
        decide: Default::default(),
        ci_commands: Default::default(),
        advice: Default::default(),
        ending: ending::State {
            kill: Arc::new(FlakyKill(std::sync::atomic::AtomicBool::new(false))),
            lost: Default::default(),
            continuing: Default::default(),
            terminals_known: Default::default(),
            launch_stops: Default::default(),
        },
        clock: Arc::new(|| 0),
        shell: "/bin/sh".into(),
        mcp_env: None,
        channel_wait: true,
        drafts: Default::default(),
        rail_view: rail_view::State::new(
            0,
            dir.path().to_owned(),
            crate::Launcher::new(
                "claude",
                dir.path().join("claude.json"),
                dir.path().join("rup"),
                None,
            ),
            rail::Rail::open_reader(&dir.path().join("agents.db")).unwrap(),
        ),
        me: std::sync::Weak::new(),
        resume_effect: None,
        spares: Default::default(),
        worktree_holds: Default::default(),
        signals: Default::default(),
        owned_reads: Default::default(),
        steer_bound: crate::STEER_BOUND,
        receipt_bound: crate::RECEIPT_BOUND,
        resume_ack_cap: None,
        first_prompt_bound: crate::FIRST_PROMPT_BOUND,
        order_pause: crate::ORDER_PAUSE,
        ready_bound: crate::MODE_READY_BOUND,
        note_repeat: crate::first_prompt::NOTE_REPEAT,
        steer: crate::SteerSettings {
            before_steer: None,
            interrupt_bound: crate::INTERRUPT_BOUND,
        },
        events: events::State::new(crate::CHANNEL_DEADLINE, Arc::new(crate::stop_judge::Absent)),
        scan: crate::Scan::new(crate::SCAN_INTERVAL),
        wiring: crate::Quiet::default().shared(),
    });
    (dir, shared)
}
