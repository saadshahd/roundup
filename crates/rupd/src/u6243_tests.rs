use std::io::{BufRead, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use proptest::prelude::*;

use super::*;
use crate::dcl5_tests::{Run, call};
use crate::facts::STALL_MS;
use crate::workstream_state::{TELL_PERIOD, Told, told_of};

#[derive(Clone, Debug)]
enum Step {
    Hook(usize, &'static str),
    Background(bool),
    Enqueue,
    Dequeue,
    DeliveryFails,
    DeliveryLands,
    Clock,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (
            0..3usize,
            prop::sample::select(vec![
                "UserPromptSubmit",
                "PreToolUse",
                "PostToolUse",
                "Stop",
                "SessionEnd",
            ])
        )
            .prop_map(|(who, hook)| Step::Hook(who, hook)),
        any::<bool>().prop_map(Step::Background),
        Just(Step::Enqueue),
        Just(Step::Dequeue),
        Just(Step::DeliveryFails),
        Just(Step::DeliveryLands),
        Just(Step::Clock),
    ]
}

async fn fresh(run: &Run) -> Told {
    let rail = call(&run.daemon, "rail.tree", Value::Null).await;
    told_of(&serde_json::from_value::<Vec<contracts::agent::RailNode>>(rail).unwrap())
}

fn told(run: &Run) -> Told {
    run.daemon.rail_told.told.lock().clone()
}

async fn settle() {
    tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(100)))
        .await
        .unwrap();
}

async fn queue_holds_an_entry(run: &Run) {
    for _ in 0..100 {
        let queue = call(&run.daemon, "workstream.queue", Value::Null).await;
        if queue["entries"].as_array().is_some_and(|e| !e.is_empty()) {
            return;
        }
        settle().await;
    }
}

fn tells(events: &mut rpc::Live) -> usize {
    let mut count = 0;
    while let Ok(event) = events.try_recv() {
        count += usize::from(matches!(
            event.data,
            contracts::EventData::RailChanged | contracts::EventData::RailNodesChanged(_)
        ));
    }
    count
}

struct Peer {
    socket: PathBuf,
    transcript: PathBuf,
    stop: Option<Arc<AtomicBool>>,
}

impl Peer {
    async fn open(run: &Run, id: &str) -> Self {
        let dir = run.dir.path();
        let wanted = format!("/{id}.sock");
        let socket = loop {
            let found = std::fs::read_dir(dir).unwrap().flatten().find_map(|file| {
                let text = std::fs::read_to_string(file.path()).ok()?;
                text.lines()
                    .find(|line| line.ends_with(&wanted))
                    .map(PathBuf::from)
            });
            if let Some(found) = found {
                break found;
            }
            settle().await;
        };
        let sessions = dir.join("sessions");
        std::fs::create_dir_all(&sessions).unwrap();
        let pid = std::process::id();
        std::fs::write(
            sessions.join(format!("{pid}.json")),
            serde_json::json!({
                "pid": pid, "sessionId": "peer", "peerProtocol": 1,
                "messagingSocketPath": socket,
            })
            .to_string(),
        )
        .unwrap();
        std::fs::write(
            sessions.join(format!("{pid}.k.key")),
            serde_json::json!({"peerToken": "t"}).to_string(),
        )
        .unwrap();
        let transcript = dir.join("transcript.jsonl");
        std::fs::write(&transcript, "").unwrap();
        let mut peer = Self {
            socket,
            transcript,
            stop: None,
        };
        peer.close();
        peer
    }

    fn close(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::SeqCst);
            let _ = std::os::unix::net::UnixStream::connect(&self.socket);
        }
        let _ = std::fs::remove_file(&self.socket);
        drop(UnixListener::bind(&self.socket).unwrap());
    }

    fn listen(&mut self) {
        if self.stop.is_some() {
            return;
        }
        let _ = std::fs::remove_file(&self.socket);
        let listener = UnixListener::bind(&self.socket).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let transcript = self.transcript.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let Ok((stream, _)) = listener.accept() else {
                    continue;
                };
                for line in std::io::BufReader::new(stream)
                    .lines()
                    .map_while(Result::ok)
                {
                    let Ok(note) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if let Some(id) = note["msg_id"].as_str() {
                        let receipt = json!({"origin":{"kind":"peer","msg_id":id}});
                        let mut file = std::fs::OpenOptions::new()
                            .append(true)
                            .open(&transcript)
                            .unwrap();
                        writeln!(file, "{receipt}").unwrap();
                    }
                }
            }
        });
    }
}

async fn waits(run: &Run) -> Vec<Value> {
    let rail = call(&run.daemon, "rail.tree", Value::Null).await;
    serde_json::from_value::<Vec<contracts::agent::RailNode>>(rail)
        .unwrap()
        .iter()
        .map(|node| json!([node.id, node.door().map(|d| d.waits.clone())]))
        .collect()
}

async fn audit(run: &Run, events: &mut rpc::Live, last: &mut (Told, Vec<Value>), step: &Step) {
    let now = (fresh(run).await, waits(run).await);
    let count = tells(events);
    assert_eq!(count > 0, now != *last, "{step:?}");
    assert_eq!(told(run), now.0, "{step:?}");
    *last = now;
}

async fn walk(steps: Vec<Step>) -> Told {
    let run = Run::start().await;
    let kids = [run.spawn("one").await, run.spawn("two").await];
    let ids = [run.door.clone(), kids[0].clone(), kids[1].clone()];
    let mut peer = Peer::open(&run, &kids[0]).await;
    run.signal_with(
        &kids[0],
        json!({"hook_event_name":"UserPromptSubmit","transcript_path":peer.transcript}),
    )
    .await;
    let mut events = run.daemon.bus.subscribe();
    settle().await;
    tokio::time::pause();
    tells(&mut events);
    let mut last = (fresh(&run).await, waits(&run).await);
    assert_eq!(told(&run), last.0);
    let mut ended = false;
    for step in steps {
        match step {
            Step::Hook(who, hook) => {
                ended |= who == 1 && hook == "SessionEnd";
                run.signal(&ids[who], hook).await
            }
            Step::Background(start) => {
                let hook = if start {
                    "SubagentStart"
                } else {
                    "SubagentStop"
                };
                run.signal_with(&ids[2], json!({"hook_event_name":hook,"agent_id":"bg"}))
                    .await;
            }
            Step::Enqueue => {
                let first = call(&run.daemon, "todo.create", json!({"title":"first"})).await;
                let todo = call(&run.daemon, "todo.create", json!({"title":"queued"})).await;
                call(
                    &run.daemon,
                    "todo.startWorkstream",
                    json!({"id":todo["id"],"name":"Later","start":{"kind":"afterTodo","todo":first["id"]}}),
                )
                .await;
                queue_holds_an_entry(&run).await;
                settle().await;
            }
            Step::Dequeue => {
                let queue = call(&run.daemon, "workstream.queue", Value::Null).await;
                if let Some(entry) = queue["entries"].get(0) {
                    call(
                        &run.daemon,
                        "workstream.dequeue",
                        json!({"workstream":entry["workstream"]}),
                    )
                    .await;
                }
            }
            Step::DeliveryFails | Step::DeliveryLands if ended => {}
            Step::DeliveryFails | Step::DeliveryLands => {
                if matches!(step, Step::DeliveryFails) {
                    peer.close();
                } else {
                    peer.listen();
                }
                call(
                    &run.daemon,
                    "message.send",
                    json!({"to":ids[1],"kind":"note","body":"note"}),
                )
                .await;
                settle().await;
                if matches!(step, Step::DeliveryLands) {
                    audit(&run, &mut events, &mut last, &step).await;
                    run.signal(&ids[1], "Stop").await;
                    settle().await;
                }
            }
            Step::Clock => {
                run.now.fetch_add(STALL_MS + 1, Ordering::SeqCst);
                tokio::time::advance(TELL_PERIOD).await;
            }
        }
        settle().await;
        audit(&run, &mut events, &mut last, &step).await;
    }
    tokio::time::resume();
    run.daemon.stop_terminals().await.unwrap();
    last.0
}

fn on_paused_clock(steps: Vec<Step>) -> Told {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(walk(steps))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 0, ..ProptestConfig::default() })]
    #[test]
    fn u6243a_saved_failures_tell_exactly_on_change(steps in prop::collection::vec(step(), 1..10)) {
        on_paused_clock(steps);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 12, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn u6243a_derived_rail_values_tell_exactly_on_change(steps in prop::collection::vec(step(), 1..10)) {
        on_paused_clock(steps);
    }
}

#[test]
fn u6243a_the_last_working_child_ending_is_told_once() {
    on_paused_clock(vec![
        Step::Hook(1, "UserPromptSubmit"),
        Step::Hook(1, "SessionEnd"),
    ]);
}

#[test]
fn u6243a_a_refused_note_is_told_and_a_received_one_is_told_again() {
    let unreachable = |told: &Told| told.values().any(|v| v.2.is_some());
    let idle = Step::Hook(1, "Stop");
    assert!(unreachable(&on_paused_clock(vec![
        idle.clone(),
        Step::DeliveryFails,
        Step::DeliveryFails,
        Step::DeliveryFails,
        Step::DeliveryFails,
    ])));
    assert!(!unreachable(&on_paused_clock(vec![
        idle,
        Step::DeliveryFails,
        Step::DeliveryLands,
    ])));
}

#[test]
fn u6243a_a_value_that_moves_out_and_back_in_one_step_is_told_each_way() {
    on_paused_clock(vec![Step::Hook(1, "Stop"), Step::DeliveryLands]);
}
