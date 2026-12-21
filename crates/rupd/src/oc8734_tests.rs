//! OC8711a, OC8711b, OC8734b, OC8734c, RC8901h: a digest event folds into its parts in O(1)
//! without rebuilding a world snapshot, and Workstream state skips unchanged reads.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use async_trait::async_trait;
use contracts::agent::{Ordinal, RailNode, StatusEvent};
use contracts::message::{Message, MessageKind, MessageStatus};
use contracts::todo::{Todo, TodoId};
use contracts::{Actor, ActorKind, EventData, Kind, Status};
use rpc::{Bus, Ctx, Module, RpcError};
use serde_json::{Value, json};

use crate::digest::{Fold, Reader};
use crate::workstream_state::{Tell, tell_once};

use super::*;

/// A store of `records` that counts its reads and moves `revision` on a write.
struct Store {
    namespace: &'static [&'static str],
    records: parking_lot::Mutex<Vec<Value>>,
    revision: AtomicU64,
    reads: AtomicUsize,
}

impl Store {
    fn new(namespace: &'static [&'static str], records: Vec<Value>) -> Arc<Self> {
        Arc::new(Self {
            namespace,
            records: parking_lot::Mutex::new(records),
            revision: AtomicU64::new(1),
            reads: AtomicUsize::new(0),
        })
    }

    fn write(&self, record: Value) {
        self.records.lock().push(record);
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    fn replace(&self, records: Vec<Value>) {
        *self.records.lock() = records;
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Module for Store {
    fn namespaces(&self) -> &'static [&'static str] {
        self.namespace
    }

    async fn call(&self, _: &Ctx, method: &str, params: Value) -> Result<Value, RpcError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if method == "pad.row" {
            let name = params["name"].as_str().unwrap_or_default();
            let found = self
                .records
                .lock()
                .iter()
                .find(|record| record["name"].as_str() == Some(name))
                .cloned();
            return match found {
                Some(row) => Ok(row),
                None => Err(RpcError::not_found(name)),
            };
        }
        rpc::reply(&*self.records.lock())
    }

    fn revision(&self) -> Option<u64> {
        Some(self.revision.load(Ordering::SeqCst))
    }
}

pub(crate) struct Fixture {
    daemon: Daemon,
    reader: Reader,
    rail: Arc<Store>,
    todos: Arc<Store>,
    pads: Arc<Store>,
    messages: Arc<Store>,
    _dir: tempfile::TempDir,
}

fn node(id: usize) -> Value {
    let kind = if id == 0 { "workstream" } else { "agent" };
    let parent = if id == 0 { None } else { Some("0") };
    serde_json::to_value(
        serde_json::from_value::<RailNode>(json!({
            "id": id.to_string(), "kind": kind, "name": id.to_string(), "parent": parent,
            "order": id, "attempt": "1", "status_revision": "1",
            "status": {"kind": "idle", "label": "", "since": 1, "finished": "0"},
            "can_resume": false, "can_make_workstream": false, "can_save_as_mode": false,
            "yolo": false, "stray": [],
        }))
        .unwrap(),
    )
    .unwrap()
}

fn todo(id: u32) -> Value {
    serde_json::to_value(todo_struct(id, "1", false, vec![])).unwrap()
}

fn todo_struct(id: u32, creator: &str, done: bool, blockers: Vec<u32>) -> Todo {
    Todo {
        id,
        title: format!("todo {id}"),
        body: String::new(),
        revision: 1,
        done,
        blockers,
        blocked: false,
        created_at: 0,
        updated_at: 0,
        creator: Actor {
            kind: ActorKind::Agent,
            id: creator.into(),
            parent: None,
        },
        home: None,
        owner: None,
        refs: vec![],
        priority: None,
        handling: None,
        pr: None,
        pr_closes: true,
        metric: None,
        kill_on: None,
    }
}

fn pad(name: &str) -> Value {
    json!({
        "incarnation": "1", "name": name, "text": "text", "updated_at": 0, "revision": 1,
        "home": null, "visibility": "shown", "creator": {"kind": "user", "id": "user", "parent": null},
    })
}

fn message_value(id: u32, from: &str, to: &str) -> Value {
    serde_json::to_value(Message {
        id,
        from: Actor {
            kind: ActorKind::Agent,
            id: from.into(),
            parent: None,
        },
        to: to.into(),
        kind: MessageKind::Note,
        body: format!("note {id}"),
        reply_to: None,
        status: MessageStatus::Delivered,
        reason: None,
        at: i64::from(id),
        waiting: None,
        resent: false,
    })
    .unwrap()
}

/// A store 100x the owner's: 1,000 Agents, 5,000 Todos and 1,000 Pads.
fn fixture() -> Fixture {
    fixture_of(1_000, 5_000, 1_000)
}

/// A store of `agents` Rail rows, `todos` Todos and `pads` Pads.
pub(crate) fn fixture_of(agents: usize, todos: usize, pads: usize) -> Fixture {
    fixture_with_messages(agents, todos, pads, 0)
}

fn fixture_with_messages(agents: usize, todos: usize, pads: usize, messages_n: usize) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let daemon = crate::auto_tests::running_daemon(dir.path());
    let rail = Store::new(&["rail"], (0..agents).map(node).collect());
    let todos = Store::new(
        &["todo"],
        (0..u32::try_from(todos).unwrap()).map(todo).collect(),
    );
    let pads = Store::new(
        &["pad"],
        (0..pads).map(|i| pad(&format!("pad-{i}"))).collect(),
    );
    let agent_count = agents.max(2).saturating_sub(1);
    let messages = Store::new(
        &["message"],
        (1..=u32::try_from(messages_n).unwrap())
            .map(|i| {
                let sender = (usize::try_from(i).unwrap() % agent_count) + 1;
                message_value(i, &sender.to_string(), "0")
            })
            .collect(),
    );
    let mut modules = daemon.modules.clone();
    for store in [&rail, &todos, &pads, &messages] {
        modules.insert(store.namespace[0], store.clone());
    }
    let reader = Reader::new(
        &modules,
        Bus::new(),
        daemon.touches.clone(),
        None,
        String::new(),
    )
    .with_agents(daemon.agents.clone());
    Fixture {
        daemon,
        reader,
        rail,
        todos,
        pads,
        messages,
        _dir: dir,
    }
}

impl Fixture {
    fn reads(&self) -> usize {
        [&self.rail, &self.todos, &self.pads, &self.messages]
            .iter()
            .map(|store| store.reads())
            .sum()
    }

    pub(crate) fn read_count(&self) -> usize {
        self.reads()
    }

    pub(crate) async fn seed_digest(
        &self,
    ) -> (Fold, messages::digest::Seen, settlement::Settlements) {
        let fold = Fold::seed(&self.reader).await.unwrap();
        let seen = messages::digest::Seen::default();
        seen.baseline_state(fold.state());
        let settlements = settlement::Settlements::in_memory().unwrap();
        (fold, seen, settlements)
    }

    pub(crate) async fn fold_digest(
        &self,
        fold: &mut Fold,
        seen: &messages::digest::Seen,
        settlements: &settlement::Settlements,
        event: &EventData,
    ) {
        let messages = self.daemon.sender.get().unwrap();
        fold.apply_event(&self.reader, messages, seen, settlements, event)
            .await
            .unwrap();
    }

    /// The Rail store, for a Messages runtime that reads it.
    pub(crate) fn rail_module(&self) -> Arc<dyn Module> {
        self.rail.clone()
    }

    pub(crate) async fn state(&self, tell: &Tell, last: &mut Option<workstream_state::Inputs>) {
        tell_once(
            &self.reader,
            &self.daemon.sender,
            &self.daemon.agents,
            &self.daemon.bus,
            tell,
            last,
        )
        .await;
    }
}

pub(crate) fn allocated(run: impl Future<Output = ()>) -> u64 {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    allocation_counter::measure(|| runtime.block_on(run)).bytes_total
}

fn thread_cpu_nanos() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
    u64::try_from(now.tv_sec)
        .unwrap_or_default()
        .saturating_mul(1_000_000_000)
        .saturating_add(u64::try_from(now.tv_nsec).unwrap_or_default())
}

#[test]
fn oc8711a_an_unchanged_digest_pass_reads_nothing_and_allocates_under_1mb() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let f = fixture();
    let (mut fold, seen, settlements) = runtime.block_on(f.seed_digest());
    let read = f.reads();
    assert!(read > 0);
    let event = EventData::TodoDeleted(TodoId { id: 999_999 });
    let bytes = allocated(f.fold_digest(&mut fold, &seen, &settlements, &event));
    assert_eq!(f.reads(), read);
    assert!(
        bytes < 1_000_000,
        "an unchanged pass allocated {bytes} bytes"
    );
}

#[test]
fn oc8711b_an_unchanged_rail_pass_allocates_under_1mb() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let f = fixture();
    let (tell, mut last) = (Tell::default(), None);
    runtime.block_on(f.state(&tell, &mut last));
    let read = f.reads();
    assert!(read > 0);
    let bytes = allocated(f.state(&tell, &mut last));
    assert_eq!(f.reads(), read);
    assert!(
        bytes < 1_000_000,
        "an unchanged pass allocated {bytes} bytes"
    );
}

#[tokio::test]
async fn oc8711a_a_changed_record_is_the_only_one_read() {
    let f = fixture();
    let (mut fold, seen, settlements) = f.seed_digest().await;
    let before = [&f.rail, &f.todos, &f.pads, &f.messages].map(|s| s.reads());
    let event = EventData::TodoCreated(Box::new(todo_struct(5_000, "1", false, vec![])));
    f.fold_digest(&mut fold, &seen, &settlements, &event).await;
    let after = [&f.rail, &f.todos, &f.pads, &f.messages].map(|s| s.reads());
    assert_eq!(fold.state().todo_count(), 5_001);
    assert_eq!(
        [
            after[0] - before[0],
            after[1] - before[1],
            after[2] - before[2],
            after[3] - before[3]
        ],
        [0, 0, 0, 0],
        "a Todo event folds directly with zero store reads"
    );
}

fn row(id: &str, kind: &str, parent: Option<&str>, status: &str) -> Value {
    serde_json::to_value(
        serde_json::from_value::<RailNode>(json!({
            "id": id, "kind": kind, "name": id, "parent": parent, "order": 0,
            "status": {"kind": status, "label": "", "since": 1, "finished": "0"},
            "can_resume": false, "can_make_workstream": false, "can_save_as_mode": false,
            "yolo": false, "stray": [],
        }))
        .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn oc8711b_a_changed_workstream_is_the_only_one_read() {
    let f = fixture();
    let rows = |child: &str| {
        vec![
            row("ws", "workstream", None, "idle"),
            row("c", "agent", Some("ws"), child),
        ]
    };
    f.rail.replace(rows("idle"));
    let mut events = f.daemon.bus.subscribe();
    let (tell, mut last) = (Tell::default(), None);
    f.state(&tell, &mut last).await;
    let before = [&f.rail, &f.todos, &f.pads, &f.messages].map(|s| s.reads());
    f.rail.replace(rows("error"));
    f.state(&tell, &mut last).await;
    let after = [&f.rail, &f.todos, &f.pads, &f.messages].map(|s| s.reads());
    assert!(after[0] > before[0], "the changed Rail is read");
    assert_eq!(
        [after[1], after[2], after[3]],
        [before[1], before[2], before[3]]
    );
    let mut told = || {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter(|e| matches!(e.data, contracts::EventData::RailNodesChanged(_)))
            .count()
    };
    assert_eq!(told(), 1, "the change is told once");
    f.state(&tell, &mut last).await;
    assert_eq!(told(), 0, "an unchanged pass tells nothing");
}

#[tokio::test]
async fn oc8734c_a_change_without_an_event_is_found() {
    let f = fixture();
    let (mut fold, seen, settlements) = f.seed_digest().await;
    let read = f.reads();
    // The write sends no event: the Bus is never told, as when a receiver lagged.
    f.pads.write(pad("late"));
    let messages = f.daemon.sender.get().unwrap();
    fold.resync(&f.reader, messages, &seen, &settlements, true)
        .await
        .unwrap();
    assert!(f.reads() > read);
    assert!(fold.state().pad_exists("late"));
}

#[test]
fn rc8901h_an_event_costs_the_same_at_100x_the_store() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let small = fixture_with_messages(10, 50, 10, 10);
    let big = fixture_with_messages(100, 5_000, 1_000, 1_000);
    let (mut s_fold, s_seen, s_settle) = rt.block_on(small.seed_digest());
    let (mut b_fold, b_seen, b_settle) = rt.block_on(big.seed_digest());

    let cases: [(&str, EventData); 5] = [
        (
            "todo.created",
            EventData::TodoCreated(Box::new(todo_struct(90_000, "1", false, vec![]))),
        ),
        (
            "todo.deleted",
            EventData::TodoDeleted(TodoId { id: 90_000 }),
        ),
        (
            "agent.status",
            EventData::AgentStatus(Box::new(StatusEvent {
                ended: false,
                end: None,
                id: "1".into(),
                attempt: Ordinal::first(),
                status_revision: Ordinal::parse("2").unwrap(),
                status: Status {
                    kind: Kind::Working,
                    label: "working".into(),
                    since: 2,
                    finished: "0".into(),
                    waiting: None,
                },
            })),
        ),
        (
            "pad.changed",
            EventData::PadChanged(contracts::pad::PadName {
                name: "pad-0".into(),
            }),
        ),
        (
            "pad.deleted",
            EventData::PadDeleted(contracts::pad::PadName {
                name: "pad-0".into(),
            }),
        ),
    ];

    for (name, event) in &cases {
        let s_reads_before = small.read_count();
        let s_bytes = allocated(small.fold_digest(&mut s_fold, &s_seen, &s_settle, event));
        let s_reads = small.read_count() - s_reads_before;

        let b_reads_before = big.read_count();
        let b_bytes = allocated(big.fold_digest(&mut b_fold, &b_seen, &b_settle, event));
        let b_reads = big.read_count() - b_reads_before;

        assert_eq!(
            s_reads, b_reads,
            "{name} read {s_reads} at 1x and {b_reads} at 100x"
        );
        assert!(
            b_bytes.abs_diff(s_bytes) * 10 <= s_bytes.max(1),
            "{name} allocated {s_bytes} bytes at 1x and {b_bytes} at 100x"
        );
    }

    // Measure CPU over a short batch of identical Todo events.
    let run_cpu_batch = |f: &Fixture,
                         fold: &mut Fold,
                         seen: &messages::digest::Seen,
                         settle: &settlement::Settlements| {
        let create = EventData::TodoCreated(Box::new(todo_struct(99_001, "1", false, vec![])));
        let delete = EventData::TodoDeleted(TodoId { id: 99_001 });
        let began = thread_cpu_nanos();
        rt.block_on(async {
            for _ in 0..40 {
                f.fold_digest(fold, seen, settle, &create).await;
                f.fold_digest(fold, seen, settle, &delete).await;
            }
        });
        thread_cpu_nanos().saturating_sub(began)
    };
    // A 1x and a 100x batch run back to back, in alternating order, form a pair. A loaded CI core
    // inflates both batches of a pair alike, so the median of the pairs' ratios cancels the load;
    // the fastest batch of each side does not, as each side's fastest may fall in a different slice.
    let mut permille: Vec<u64> = (0..60)
        .map(|pair| {
            let (s_cpu, b_cpu) = if pair % 2 == 0 {
                let s_cpu = run_cpu_batch(&small, &mut s_fold, &s_seen, &s_settle);
                (s_cpu, run_cpu_batch(&big, &mut b_fold, &b_seen, &b_settle))
            } else {
                let b_cpu = run_cpu_batch(&big, &mut b_fold, &b_seen, &b_settle);
                (
                    run_cpu_batch(&small, &mut s_fold, &s_seen, &s_settle),
                    b_cpu,
                )
            };
            b_cpu.saturating_mul(1_000) / s_cpu.max(1)
        })
        .collect();
    permille.sort_unstable();
    let median = permille[permille.len() / 2];
    assert!(
        median.abs_diff(1_000) <= 100,
        "digest event CPU at 100x was {median}‰ of 1x, the median of {} paired batches",
        permille.len()
    );

    let s_todos: Vec<Todo> = (0..50_u32)
        .map(|i| todo_struct(i, "1", false, vec![]))
        .collect();
    let b_todos: Vec<Todo> = (0..5_000_u32)
        .map(|i| todo_struct(i, "1", false, vec![]))
        .collect();
    let mut s_waits = crate::waits::WaitFold::seed(&s_todos);
    let mut b_waits = crate::waits::WaitFold::seed(&b_todos);
    let wait_event = EventData::TodoCreated(Box::new(todo_struct(99_002, "1", false, vec![1])));
    let s_wait_bytes = allocation_counter::measure(|| {
        s_waits.apply(&wait_event);
    })
    .bytes_total;
    let b_wait_bytes = allocation_counter::measure(|| {
        b_waits.apply(&wait_event);
    })
    .bytes_total;
    assert!(
        b_wait_bytes.abs_diff(s_wait_bytes) * 10 <= s_wait_bytes.max(1),
        "waits fold allocated {s_wait_bytes} at 1x and {b_wait_bytes} at 100x"
    );
}

#[tokio::test]
async fn rc8901h_folded_parts_equal_a_fresh_build() {
    use crate::auto_tests::{as_door, call};

    let dir = tempfile::tempdir().unwrap();
    let daemon = crate::tests::daemon_in(&dir.path().join("data"));
    let mut events = daemon.bus.subscribe();

    let door = call(&daemon, "rail.createWorkstream", json!({"name": "ship"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = call(&daemon, "rail.createWorkstream", json!({"name": "other"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Seed before mutations, then drain every Bus event produced by real RPC calls.
    while events.try_recv().is_ok() {}
    let reader = daemon.reader();
    let mut fold = Fold::seed(&reader).await.unwrap();
    let mut waits_fold = crate::waits::WaitFold::seed(&daemon.todos.list_all().unwrap());
    let seen = messages::digest::Seen::default();
    seen.baseline_state(fold.state());
    let settlements = settlement::Settlements::in_memory().unwrap();
    let messages = daemon.sender.get().unwrap();

    let t1 = as_door(&daemon, &door, "todo.create", json!({"title": "first"})).await["id"]
        .as_u64()
        .unwrap();
    let t2 = as_door(
        &daemon,
        &door,
        "todo.create",
        json!({"title": "second", "blockers": [t1]}),
    )
    .await["id"]
        .as_u64()
        .unwrap();
    call(&daemon, "todo.move", json!({"id": t1, "home": door})).await;
    call(
        &daemon,
        "todo.update",
        json!({"id": t1, "title": "first-edited"}),
    )
    .await;
    call(&daemon, "todo.complete", json!({"id": t1})).await;
    call(&daemon, "todo.reopen", json!({"id": t1})).await;
    call(
        &daemon,
        "todo.delete",
        json!({"ids": [t2], "operation": "rc8901h-del"}),
    )
    .await;

    // 2. Pad create, write, rename, delete.
    let p1 = as_door(
        &daemon,
        &door,
        "pad.create",
        json!({"name": "plan", "text": "v1"}),
    )
    .await;
    as_door(
        &daemon,
        &door,
        "pad.write",
        json!({"name": "plan", "text": "v2", "expectedRevision": p1["revision"]}),
    )
    .await;
    as_door(
        &daemon,
        &door,
        "pad.rename",
        json!({"name": "plan", "newName": "plan-v2", "expectedIncarnation": p1["incarnation"]}),
    )
    .await;
    as_door(
        &daemon,
        &door,
        "pad.create",
        json!({"name": "ephemeral", "text": "bye"}),
    )
    .await;
    call(
        &daemon,
        "pad.delete",
        json!({"name": "ephemeral", "operation": "rc8901h-pad-del"}),
    )
    .await;

    // 3. Rail rename and Message send.
    call(
        &daemon,
        "rail.rename",
        json!({"id": door, "name": "ship-renamed"}),
    )
    .await;
    as_door(
        &daemon,
        &door,
        "message.send",
        json!({"to": other, "kind": "question", "body": "ready?"}),
    )
    .await;

    // Fold every emitted event in arrival order.
    let mut folded_count = 0usize;
    while let Ok(event) = events.try_recv() {
        waits_fold.apply(&event.data);
        fold.apply_event(&reader, messages, &seen, &settlements, &event.data)
            .await
            .unwrap();
        folded_count += 1;
    }
    assert!(
        folded_count >= 10,
        "expected real events, saw {folded_count}"
    );

    let fresh = reader.load_state().await.unwrap();
    assert_eq!(
        fold.state(),
        &fresh,
        "folded digest parts must equal a fresh full build"
    );
    let fresh_waits = crate::waits::waits(&daemon.todos.list_all().unwrap());
    assert_eq!(
        waits_fold.waits(),
        &fresh_waits,
        "folded waits must equal a fresh full build"
    );
}
