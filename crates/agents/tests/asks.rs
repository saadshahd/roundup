#![allow(clippy::disallowed_methods)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "asks/dropped.rs"]
mod dropped;
#[path = "asks/guess.rs"]
mod guess;
#[path = "asks/pick_title.rs"]
mod pick_title;
#[path = "asks/placement.rs"]
mod placement;
#[path = "asks/queued.rs"]
mod queued;
#[path = "asks/readiness.rs"]
mod readiness;
#[path = "asks/submission.rs"]
mod submission;

use agents::{
    Asks,
    placement::{AskPart, Destination, Placement, Request},
};
use async_trait::async_trait;
use contracts::{Actor, ActorKind};
use rpc::{Bus, Ctx, Module, code};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

struct Call {
    request: Request,
    answer: oneshot::Sender<Vec<AskPart>>,
}
struct Controlled {
    calls: mpsc::UnboundedSender<Call>,
    count: Arc<AtomicUsize>,
}
#[async_trait]
impl Placement for Controlled {
    async fn call(&self, _: &str, request: &Request) -> Result<Vec<AskPart>, String> {
        self.count.fetch_add(1, Ordering::SeqCst);
        let (answer, result) = oneshot::channel();
        self.calls
            .send(Call {
                request: request.clone(),
                answer,
            })
            .unwrap();
        result.await.map_err(|_| "observer ended".into())
    }
}
struct Harness {
    asks: Asks,
    agents: Arc<agents::Agents>,
    ctx: Ctx,
    calls: mpsc::UnboundedReceiver<Call>,
    count: Arc<AtomicUsize>,
}
impl Harness {
    fn open(dir: &std::path::Path) -> Self {
        Self::open_with(dir, "false")
    }
    fn open_with(dir: &std::path::Path, claude: &str) -> Self {
        let bus = Bus::new();
        let ctx = Ctx {
            actor: Actor::user(),
            bus: bus.clone(),
            touches: Arc::new(provenance::Touches::open(dir).unwrap()),
        };
        let terminals = Arc::new(terminal::Terminals::open(dir, bus.clone()).unwrap());
        let agents = Arc::new(
            agents::Agents::open_with(
                dir,
                bus.clone(),
                terminals,
                agents::claude_code::Launcher::new(
                    claude,
                    dir.join("config"),
                    dir.join("rup"),
                    None,
                ),
                agents::worktree::Git::from_env(),
                agents::Quiet::default().shared(),
            )
            .unwrap(),
        );
        let (tx, calls) = mpsc::unbounded_channel();
        let count = Arc::new(AtomicUsize::new(0));
        let asks = Asks::open(
            dir,
            bus.clone(),
            agents.clone(),
            Arc::new(Controlled {
                calls: tx,
                count: count.clone(),
            }),
        )
        .unwrap();
        Self {
            asks,
            agents,
            ctx,
            calls,
            count,
        }
    }
    async fn send(&self, text: &str) -> Value {
        self.asks
            .call(&self.ctx, "ask.send", json!({"text":text}))
            .await
            .unwrap()
    }
    async fn list(&self) -> Value {
        self.asks
            .call(&self.ctx, "ask.list", Value::Null)
            .await
            .unwrap()
    }
    async fn waiting(&mut self, text: &str) -> Value {
        let mut events = self.ctx.bus.subscribe();
        let ask = self.send(text).await;
        let call = self.calls.recv().await.unwrap();
        call.answer
            .send(vec![AskPart {
                project: None,
                text: text.into(),
                destination: Destination::Unclear {
                    question: "Where?".into(),
                    candidates: vec![],
                },
            }])
            .unwrap();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
                .await
                .unwrap()
                .unwrap();
            if let contracts::EventData::AskChanged { ask: changed } = event.data {
                let changed = serde_json::to_value(changed).unwrap();
                if changed["id"] == ask["id"] && changed["parts"][0]["state"] == "waiting" {
                    return changed;
                }
            }
        }
    }
}

struct Recorder {
    refuse: Arc<AtomicBool>,
    writer: Box<dyn std::io::Write + Send>,
    tx: mpsc::UnboundedSender<Vec<u8>>,
    bytes: Vec<u8>,
}
impl std::io::Write for Recorder {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("Terminal refused the write"));
        }
        let n = self.writer.write(bytes)?;
        self.bytes.extend_from_slice(&bytes[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.writer.flush()?;
        self.tx.send(std::mem::take(&mut self.bytes)).unwrap();
        Ok(())
    }
}
const ASK_BOUND: Duration = Duration::from_secs(1);

fn corrupt_oldest(dir: &std::path::Path) {
    let db = rusqlite::Connection::open(dir.join("project.db")).unwrap();
    db.execute(
        "INSERT INTO asks (seq,id,text,at) VALUES (-1,'old','old',0)",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO ask_parts (ask,ord,text,placement,state) VALUES ('old',0,'old','{\"kind\":\"bogus\"}','waiting')",
        [],
    )
    .unwrap();
    for newer in 1..=5 {
        db.execute(
            "INSERT INTO asks (seq,id,text,at) VALUES (?1,?1,'newer',0)",
            [newer],
        )
        .unwrap();
    }
}

struct DoorHarness {
    h: Harness,
    bytes: mpsc::UnboundedReceiver<Vec<u8>>,
    terminals: Arc<terminal::Terminals>,
    refuse: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
}
impl DoorHarness {
    fn open(dir: &std::path::Path) -> Self {
        Self::open_with_bound(dir, ASK_BOUND)
    }
    fn open_with_bound(dir: &std::path::Path, bound: Duration) -> Self {
        Self::open_with_program(dir, bound, None)
    }
    fn open_with_program(dir: &std::path::Path, bound: Duration, program: Option<&str>) -> Self {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("program");
        let rup = dir.join("rup");
        std::fs::write(&rup, "").unwrap();
        std::fs::write(&bin,"#!/bin/sh\nif [ \"$1\" = plugin ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nstty raw -echo\nprintf '\\033]0;✳ Claude Code\\007'\nexec cat >/dev/null\n").unwrap();
        if let Some(program) = program {
            std::fs::write(&bin, program).unwrap();
        }
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let bus = Bus::new();
        let ctx = Ctx {
            actor: Actor::user(),
            bus: bus.clone(),
            touches: Arc::new(provenance::Touches::open(dir).unwrap()),
        };
        let (tx, bytes) = mpsc::unbounded_channel();
        let refuse = Arc::new(AtomicBool::new(false));
        let refused = refuse.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let gone = ended.clone();
        let terminals = Arc::new(
            terminal::Terminals::open(dir, bus.clone())
                .unwrap()
                .with_input_writer(move |writer| {
                    Box::new(Recorder {
                        refuse: refused.clone(),
                        writer,
                        tx: tx.clone(),
                        bytes: vec![],
                    })
                }),
        );
        let agents = Arc::new(
            agents::Agents::open_with(
                dir,
                bus.clone(),
                terminals.clone(),
                agents::claude_code::Launcher::new(
                    bin.to_str().unwrap(),
                    dir.join("config"),
                    rup,
                    None,
                ),
                agents::worktree::Git::from_env(),
                agents::Quiet::default()
                    .with_context(|| "Context must not enter a new Ask's Steer".into())
                    .with_inbox(|_, _| {})
                    .shared(),
            )
            .unwrap()
            .with_steer_bound(bound)
            .with_receipt_bound(bound)
            .with_steer_effect(move |_| {
                if gone.load(Ordering::SeqCst) {
                    Err(rpc::RpcError::not_found("Door ended before write"))
                } else {
                    Ok(())
                }
            }),
        );
        let (tx, calls) = mpsc::unbounded_channel();
        let count = Arc::new(AtomicUsize::new(0));
        let asks = Asks::open(
            dir,
            bus.clone(),
            agents.clone(),
            Arc::new(Controlled {
                calls: tx,
                count: count.clone(),
            }),
        )
        .unwrap();
        Self {
            h: Harness {
                asks,
                agents,
                ctx,
                calls,
                count,
            },
            bytes,
            terminals,
            refuse,
            ended,
        }
    }
    async fn signal(&self, id: &str, event: &str) {
        let tree = self
            .h
            .agents
            .call(&self.h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap();
        let node = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap();
        self.h
            .agents
            .call(
                &self.h.ctx,
                "agent.signal",
                json!({"id":id,"attempt":node["attempt"],"payload":{"hook_event_name":event}}),
            )
            .await
            .unwrap();
    }
    async fn read_write(&mut self) -> Vec<u8> {
        tokio::time::timeout(Duration::from_secs(5), self.bytes.recv())
            .await
            .unwrap()
            .unwrap()
    }
    async fn read(&mut self) -> Vec<u8> {
        let mut steer = vec![];
        while !steer.ends_with(b"\r") {
            steer.extend(self.read_write().await);
        }
        steer
    }
    async fn workstream(&self) -> String {
        self.h.agents.call(&self.h.ctx,"rail.createWorkstream",json!({"name":"Work","order":{"kind":"work","title":"Work","ask":"initial","limits":[]}})).await.unwrap()["id"].as_str().unwrap().into()
    }
    async fn start(&mut self, id: &str) {
        let mut events = self.h.ctx.bus.subscribe();
        let node = self
            .h
            .agents
            .call(&self.h.ctx, "rail.startDoor", json!({"id":id}))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let contracts::EventData::AgentStatus(status) = events.recv().await.unwrap().data
                    && status.id == id
                    && status.status.label == "working"
                {
                    break;
                }
            }
        })
        .await
        .unwrap();
        self.signal(id, "SessionStart").await;
        assert_eq!(
            self.h
                .agents
                .first_steer_completion(id, node["attempt"].as_str().unwrap())
                .await
                .unwrap(),
            agents::FirstSteerCompletion::Submitted
        );
    }
    async fn changed(&self, events: &mut rpc::Live, id: &Value, state: &str) -> Value {
        self.changed_within(events, id, state, Some(Duration::from_secs(5)))
            .await
    }
    async fn changed_within(
        &self,
        events: &mut rpc::Live,
        id: &Value,
        state: &str,
        within: Option<Duration>,
    ) -> Value {
        loop {
            let received = match within {
                Some(within) => tokio::time::timeout(within, events.recv()).await.unwrap(),
                None => events.recv().await,
            };
            let wire = serde_json::to_value(received.unwrap()).unwrap();
            if wire["data"]["ask"]["id"] == *id && wire["data"]["ask"]["parts"][0]["state"] == state
            {
                return wire["data"]["ask"].clone();
            }
        }
    }
    async fn stop(&self) {
        for terminal in self.terminals.list().await {
            if terminal.running {
                self.terminals.kill(&terminal.id).await.unwrap();
            }
        }
    }
}
fn paste(text: &str) -> Vec<u8> {
    format!("\x1b[200~{text}\x1b[201~\r").into_bytes()
}

#[tokio::test]
async fn a41_the_door_gets_the_users_words_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.h.agents
        .call(&f.h.ctx, "rail.rename", json!({"id":id,"name":"Café Work"}))
        .await
        .unwrap();
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@CAFÉ WORK /skill café\n  🚀  ").await;
    assert_eq!(f.read().await, paste("/skill café\n  🚀  "));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    assert_eq!(f.h.count.load(Ordering::SeqCst), 0);
    f.stop().await;
}

#[tokio::test]
async fn a41_the_enter_is_its_own_write_after_the_paste() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work hello").await;
    assert_eq!(f.read_write().await, b"\x1b[200~hello\x1b[201~");
    assert_eq!(f.read_write().await, b"\r");
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    f.stop().await;
}

#[tokio::test]
async fn a41_a_busy_door_gets_the_part_at_its_next_idle() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    assert!(f.bytes.try_recv().is_err());
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("later"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    f.stop().await;
}

#[tokio::test]
async fn a41_two_parts_for_one_door_go_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let one = f.h.send("@Work one").await;
    f.changed(&mut events, &one["id"], "queued").await;
    let two = f.h.send("@Work two").await;
    f.changed(&mut events, &two["id"], "queued").await;
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("one"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &one["id"], "typed").await;
    assert!(f.bytes.try_recv().is_err());
    assert_eq!(f.h.list().await[0]["parts"][0]["state"], "queued");
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("two"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &two["id"], "typed").await;
    f.stop().await;
}

#[tokio::test]
async fn a41_a_stopped_door_is_started_first() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    loop {
        if matches!(
            tokio::time::timeout(Duration::from_secs(5), events.recv())
                .await
                .unwrap()
                .unwrap()
                .data,
            contracts::EventData::RailChanged
        ) {
            break;
        }
    }
    f.signal(&id, "SessionStart").await;
    f.signal(&id, "UserPromptSubmit").await;
    assert!(f.bytes.try_recv().is_err());
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("later"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    f.stop().await;
}

#[tokio::test]
async fn a42_a_new_part_makes_and_starts_one_workstream_with_the_ask_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open_with_program(dir.path(), ASK_BOUND, Some(readiness::PROGRAM));
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("/skill café").await;
    f.h.calls
        .recv()
        .await
        .unwrap()
        .answer
        .send(vec![AskPart {
            project: None,
            text: "/skill café".into(),
            destination: Destination::New {
                title: "Café".into(),
            },
        }])
        .unwrap();
    let id = loop {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event.data, contracts::EventData::RailChanged) {
            let tree =
                f.h.agents
                    .call(&f.h.ctx, "rail.tree", Value::Null)
                    .await
                    .unwrap();
            if tree[0]["terminal_id"].is_string() {
                break tree[0]["id"].as_str().unwrap().to_owned();
            }
        }
    };
    readiness::star(&f, dir.path(), &id).await;
    f.signal(&id, "SessionStart").await;
    assert_eq!(f.read().await, paste("/skill café"));
    f.signal(&id, "UserPromptSubmit").await;
    let typed = f.changed(&mut events, &ask["id"], "typed").await;
    assert_eq!(typed["parts"][0]["placement"]["workstream"], id);
    let tree =
        f.h.agents
            .call(&f.h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap();
    assert_eq!(tree.as_array().unwrap().len(), 1);
    assert_eq!(tree[0]["work"]["ask"], "/skill café");
    f.stop().await;
}

#[tokio::test]
async fn a42_dropping_a_placing_part_delivers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let ask = h.send("tidy the docs").await;
    let _call = h.calls.recv().await.unwrap();
    let mut events = h.ctx.bus.subscribe();
    let dropped = h
        .asks
        .call(
            &h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
        )
        .await
        .unwrap();
    assert_eq!(dropped["parts"][0]["state"], "dropped");
    let event = tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        event.data,
        contracts::EventData::AskChanged { .. }
    ));
    let again = h
        .asks
        .call(
            &h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
        )
        .await
        .unwrap_err();
    assert_eq!(again.code, code::CONFLICT);
}

#[tokio::test]
async fn a42_a_placement_answer_for_a_dropped_part_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::open(dir.path());
    let ask = h.send("tidy the docs").await;
    let call = h.calls.recv().await.unwrap();
    h.asks
        .call(
            &h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
        )
        .await
        .unwrap();
    call.answer
        .send(vec![AskPart {
            project: None,
            text: "tidy the docs".into(),
            destination: Destination::Unclear {
                question: "Where?".into(),
                candidates: vec![],
            },
        }])
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let list = h.list().await;
    assert_eq!(list[0]["parts"].as_array().unwrap().len(), 1);
    assert_eq!(list[0]["parts"][0]["state"], "dropped");
    let tree = h
        .agents
        .call(&h.ctx, "rail.tree", Value::Null)
        .await
        .unwrap();
    assert_eq!(tree.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn a42_a_pick_routes_the_original_words_without_a_placement_call() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let ask = f.h.waiting("/skill picked café").await;
    let mut events = f.h.ctx.bus.subscribe();
    f.h.asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"workstream","id":id}}),
        )
        .await
        .unwrap();
    assert_eq!(f.read().await, paste("/skill picked café"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    assert_eq!(f.h.count.load(Ordering::SeqCst), 1);
    f.stop().await;
}

#[tokio::test]
async fn a42_a_failed_start_leaves_no_workstream_and_can_be_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    std::fs::remove_file(dir.path().join("program")).unwrap();
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("new work").await;
    f.h.calls
        .recv()
        .await
        .unwrap()
        .answer
        .send(vec![AskPart {
            project: None,
            text: "new work".into(),
            destination: Destination::New {
                title: "New work".into(),
            },
        }])
        .unwrap();
    let failed = f.changed(&mut events, &ask["id"], "failed").await;
    assert!(failed["parts"][0]["reason"].is_string());
    assert_eq!(
        f.h.agents
            .call(&f.h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap(),
        json!([])
    );
    let dropped =
        f.h.asks
            .call(
                &f.h.ctx,
                "ask.pick",
                json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
            )
            .await
            .unwrap();
    assert_eq!(dropped["parts"][0]["state"], "dropped");
    assert_eq!(f.h.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a41_removing_a_workstream_fails_its_queued_part() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    f.h.agents
        .call(&f.h.ctx, "rail.remove", json!({"id":id}))
        .await
        .unwrap();
    let failed = f.changed(&mut events, &ask["id"], "failed").await;
    assert_eq!(failed["parts"][0]["reason"], "the Workstream was removed");
    let mut typed = vec![];
    while let Ok(chunk) = f.bytes.try_recv() {
        typed.extend(chunk);
    }
    assert_eq!(
        typed,
        agents::claude_code::EXIT_KEY.repeat(agents::claude_code::EXIT_PRESSES)
    );
    f.stop().await;
}

#[test]
fn a9543e_a_part_typed_by_a_killed_daemon_is_told_and_never_typed_twice() {
    const OBSERVER: &str = "ROUNDUP_A41_CRASH_STORE";
    let runtime = || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    };
    if let Some(path) = std::env::var_os(OBSERVER) {
        runtime().block_on(async {
            let mut f = DoorHarness::open(std::path::Path::new(&path));
            let id = f.workstream().await;
            f.start(&id).await;
            f.h.send("@Work once").await;
            assert_eq!(f.read().await, paste("once"));
            std::process::exit(0);
        });
        unreachable!();
    }
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a9543e_a_part_typed_by_a_killed_daemon_is_told_and_never_typed_twice",
            "--nocapture",
        ])
        .env(OBSERVER, dir.path())
        .status()
        .unwrap();
    assert!(status.success());
    runtime().block_on(async {
        let h = Harness::open(dir.path());
        let asks = h.list().await;
        let part = &asks[0]["parts"][0];
        assert_eq!(part["state"], "failed");
        assert!(part["reason"].as_str().unwrap().contains("Terminal"));
        assert_eq!(part["text"], "once");
        assert_eq!(h.count.load(Ordering::SeqCst), 0);
        let tree = h
            .agents
            .call(&h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap();
        assert_eq!(tree[0]["status"]["kind"], "done");
    });
}

#[tokio::test]
async fn a42_picking_new_uses_the_first_six_words_as_its_title() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let ask = f.h.waiting("one two three four five six seven").await;
    let mut events = f.h.ctx.bus.subscribe();
    f.h.asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"new"}}),
        )
        .await
        .unwrap();
    let id = loop {
        if matches!(
            tokio::time::timeout(Duration::from_secs(5), events.recv())
                .await
                .unwrap()
                .unwrap()
                .data,
            contracts::EventData::RailChanged
        ) {
            let tree =
                f.h.agents
                    .call(&f.h.ctx, "rail.tree", Value::Null)
                    .await
                    .unwrap();
            if tree[0]["terminal_id"].is_string() {
                assert_eq!(tree[0]["work"]["title"], "one two three four five six");
                break tree[0]["id"].as_str().unwrap().to_owned();
            }
        }
    };
    f.signal(&id, "SessionStart").await;
    assert_eq!(f.read().await, paste("one two three four five six seven"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    assert_eq!(f.h.count.load(Ordering::SeqCst), 1);
    f.stop().await;
}

#[tokio::test]
async fn a2703a_failed_ask_reason_uses_rail_name() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open_with_bound(dir.path(), Duration::from_millis(100));
    rusqlite::Connection::open(dir.path().join("project.db")).unwrap()
        .execute_batch("DELETE FROM sqlite_sequence WHERE name = 'nodes'; INSERT INTO sqlite_sequence(name,seq) VALUES('nodes',7012)").unwrap();
    let id = f.workstream().await;
    f.start(&id).await;
    for name in ["sad", "glad"] {
        f.h.agents
            .call(&f.h.ctx, "rail.rename", json!({"id":id,"name":name}))
            .await
            .unwrap();
        let mut events = f.h.ctx.bus.subscribe();
        let ask = f.h.send(&format!("@{name} hello")).await;
        f.read().await;
        let failed = f.changed(&mut events, &ask["id"], "failed").await;
        let reason = failed["parts"][0]["reason"].as_str().unwrap();
        assert!(
            reason.starts_with(&format!("{name} did not accept the prompt")),
            "{reason}"
        );
    }
    f.stop().await;
}

#[tokio::test]
async fn a41_the_part_reads_typed_before_the_wait_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work hello").await;
    assert_eq!(f.read().await, paste("hello"));
    f.changed(&mut events, &ask["id"], "typed").await;
    f.signal(&id, "UserPromptSubmit").await;
    f.stop().await;
}

#[tokio::test]
async fn a41_a_clear_ask_ends_typed_never_failed() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work /clear").await;
    assert_eq!(f.read().await, paste("/clear"));
    f.signal(&id, "SessionStart").await;
    let observed = tokio::time::timeout(ASK_BOUND * 2, async {
        loop {
            let wire = serde_json::to_value(events.recv().await.unwrap()).unwrap();
            if wire["data"]["ask"]["id"] == ask["id"] {
                assert_ne!(wire["data"]["ask"]["parts"][0]["state"], "failed");
            }
        }
    })
    .await;
    assert!(observed.is_err());
    assert_eq!(f.h.list().await[0]["parts"][0]["state"], "typed");
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}

#[tokio::test]
async fn a41_a_real_non_acceptance_still_fails() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work /model").await;
    assert_eq!(f.read().await, paste("/model"));
    f.changed(&mut events, &ask["id"], "typed").await;
    let failed = f.changed(&mut events, &ask["id"], "failed").await;
    assert!(
        failed["parts"][0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("Work did not accept the prompt; the text was typed"),
    );
    assert_eq!(f.read_write().await, b"\r");
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}

#[tokio::test]
async fn a41_a_failed_write_or_ended_door_fails_without_sent() {
    for ended in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut f = DoorHarness::open(dir.path());
        let id = f.workstream().await;
        f.start(&id).await;
        f.refuse.store(!ended, Ordering::SeqCst);
        f.ended.store(ended, Ordering::SeqCst);
        let mut events = f.h.ctx.bus.subscribe();
        let ask = f.h.send("@Work /clear").await;
        let failed = loop {
            let wire = serde_json::to_value(
                tokio::time::timeout(ASK_BOUND * 2, events.recv())
                    .await
                    .unwrap()
                    .unwrap(),
            )
            .unwrap();
            if wire["data"]["ask"]["id"] == ask["id"] {
                let part = &wire["data"]["ask"]["parts"][0];
                assert_ne!(part["state"], "typed");
                if part["state"] == "failed" {
                    break part.clone();
                }
            }
        };
        let reason = if ended {
            "the Door ended before this reached it".to_owned()
        } else {
            "Work did not accept the prompt; the text was typed".to_owned()
        };
        assert!(
            failed["reason"].as_str().unwrap().starts_with(&reason),
            "{failed}"
        );
        assert!(f.bytes.try_recv().is_err());
        f.stop().await;
    }
}

#[tokio::test]
async fn a7498a_an_ask_part_written_without_a_receipt_stays_typed() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open_with_program(dir.path(), ASK_BOUND, Some(readiness::PROGRAM));
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("write the notes").await;
    f.h.calls
        .recv()
        .await
        .unwrap()
        .answer
        .send(vec![AskPart {
            project: None,
            text: "write the notes".into(),
            destination: Destination::New {
                title: "Notes".into(),
            },
        }])
        .unwrap();
    let id = loop {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event.data, contracts::EventData::RailChanged) {
            let tree =
                f.h.agents
                    .call(&f.h.ctx, "rail.tree", Value::Null)
                    .await
                    .unwrap();
            if tree[0]["terminal_id"].is_string() {
                break tree[0]["id"].as_str().unwrap().to_owned();
            }
        }
    };
    readiness::star(&f, dir.path(), &id).await;
    f.signal(&id, "SessionStart").await;
    assert_eq!(f.read().await, paste("write the notes"));
    assert_eq!(f.read_write().await, b"\r");
    f.changed(&mut events, &ask["id"], "typed").await;
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}
