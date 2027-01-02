use super::{CONVERSATION, json};
use crate::common::{Fixture, status_of};
use contracts::Kind;
use rpc::Module;

const LAUNCHES: &str = "echo started >> \"$(dirname \"$0\")/launches.log\"\nexec sleep 30";

async fn ack(f: &Fixture, id: &str, source: &str) {
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": source}}),
    )
    .await
    .unwrap();
}

async fn resumed(f: &Fixture, method: &str, id: &str) {
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let before = f.attempt(id).await;
    let resuming = f.call(method, json!({"id": id}));
    let acking = async {
        f.until_attempt_changed(id, &before).await;
        ack(f, id, "resume").await;
    };
    let (resumed, ()) = tokio::join!(resuming, acking);
    resumed.unwrap();
}

async fn running_pair() -> (Fixture, String, String) {
    let f = Fixture::running(LAUNCHES);
    let ws = f.workstream("ws", None).await;
    f.call("rail.startDoor", json!({"id": ws})).await.unwrap();
    ack(&f, &ws, "startup").await;
    launched(&f, 1).await;
    let agent = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &agent, "startup").await;
    launched(&f, 2).await;
    resumed(&f, "rail.startDoor", &ws).await;
    launched(&f, 3).await;
    resumed(&f, "agent.resume", &agent).await;
    launched(&f, 4).await;
    (f, ws, agent)
}

async fn launched(f: &Fixture, n: usize) {
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(10));
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while launches(f) < n {
            tick.tick().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("launch line {n} logs in time"));
}

fn record(f: &Fixture, id: &str) -> serde_json::Value {
    let body = std::fs::read(f.dir.path().join("owners").join(format!("{id}.json"))).unwrap();
    serde_json::from_slice(&body).unwrap()
}

async fn pid(f: &Fixture, id: &str) -> u32 {
    let tree = f.tree().await;
    let terminal = tree.iter().find(|n| n.id == id).unwrap().terminal_id();
    f.terminals
        .program_pid(&terminal.expect("a Terminal"))
        .expect("a program")
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .status()
        .unwrap()
        .success()
}

fn launches(f: &Fixture) -> usize {
    std::fs::read_to_string(f.dir.path().join("launches.log"))
        .unwrap_or_default()
        .lines()
        .count()
}

#[tokio::test]
async fn ukr1_a_resumed_door_and_a_resumed_agent_save_their_owner_record() {
    let (f, ws, agent) = running_pair().await;

    for id in [&ws, &agent] {
        assert_eq!(
            record(&f, id)["attempt"].as_str().unwrap(),
            f.attempt(id).await,
            "{id}'s record names its current Attempt"
        );
    }
}

#[tokio::test]
async fn ukr2_reopen_reattaches_a_door_and_a_resumed_agent_on_the_same_terminal_and_attempt() {
    let (f, ws, agent) = running_pair().await;
    let (door_pid, agent_pid) = (pid(&f, &ws).await, pid(&f, &agent).await);
    let (door_attempt, agent_attempt) = (f.attempt(&ws).await, f.attempt(&agent).await);
    let launched = launches(&f);

    let f = f.reopen_over_core();
    let mut kept = f.agents.reattach_owners().await;
    kept.sort();

    let mut both = vec![ws.clone(), agent.clone()];
    both.sort();
    assert_eq!(kept, both);
    let tree = f.tree().await;
    for (id, pid_before, attempt) in [
        (&ws, door_pid, door_attempt),
        (&agent, agent_pid, agent_attempt),
    ] {
        assert_ne!(
            status_of(&tree, id).kind,
            Kind::Done,
            "{id} reports running"
        );
        assert_eq!(f.attempt(id).await, attempt);
        assert_eq!(pid(&f, id).await, pid_before, "{id} keeps its program");
    }
    assert_eq!(launches(&f), launched, "nothing new launches");
}

#[tokio::test]
async fn ukr3_a_start_after_reopen_leaves_the_live_program_alive() {
    let (f, ws, agent) = running_pair().await;
    let (door_pid, agent_pid) = (pid(&f, &ws).await, pid(&f, &agent).await);
    std::fs::remove_file(f.dir.path().join("owners").join(format!("{agent}.json"))).unwrap();

    let f = f.reopen_over_core();
    f.agents.reattach_owners().await;
    let _ = f.call("rail.startDoor", json!({"id": ws})).await;
    let _ = f.call("agent.resume", json!({"id": agent})).await;

    assert!(alive(door_pid), "the Door's program is alive");
    assert!(alive(agent_pid), "the Agent's program is alive");
}

#[tokio::test]
async fn ukr4_reattach_keeps_the_channel_state_and_arms_no_deadline() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &id, "startup").await;
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: id.clone(),
        parent: None,
    };
    f.agents
        .call(&ctx, "agent.channelUp", json!({"id": id}))
        .await
        .unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.channel(), Some(contracts::agent::Channel::Up));
}

#[tokio::test]
async fn ukr4a_a_channel_unread_at_the_exit_settles_after_the_reattach() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &id, "startup").await;
    let recorded = record(&f, &id);
    assert_eq!(recorded["status"]["kind"], "idle");
    assert_eq!(recorded["channel"], serde_json::Value::Null);

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    f.core_turn(&id).await;

    let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.channel(), Some(contracts::agent::Channel::Missing));
}

#[tokio::test]
async fn a8473k_a_signal_before_the_owner_record_survives_a_reopen() {
    let (f, _ws, agent) = running_pair().await;
    let tree = f.tree().await;
    assert_eq!(
        status_of(&tree, &agent).kind,
        Kind::Idle,
        "the resumed Agent is quiet"
    );
    assert_eq!(
        record(&f, &agent)["status"]["kind"],
        "idle",
        "the record starts from the live run's Status"
    );

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await.len(), 2);

    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &agent).kind, Kind::Idle);
}

#[tokio::test]
async fn a8473k_a_reattached_quiet_run_resolves_to_idle() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &id, "startup").await;
    let path = f.dir.path().join("owners").join(format!("{id}.json"));
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["status"] = serde_json::Value::Null;
    stored["channel"] = serde_json::Value::Null;
    std::fs::write(&path, stored.to_string()).unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);
    let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.channel(), Some(contracts::agent::Channel::Pending));

    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    f.core_turn(&id).await;

    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.channel(), Some(contracts::agent::Channel::Missing));
}

#[tokio::test]
async fn ae11666d_owner_file_left_stale_is_repaired_at_start() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &id, "startup").await;
    let uninterrupted = record(&f, &id);
    let path = f.dir.path().join("owners").join(format!("{id}.json"));
    let mut stale = uninterrupted.clone();
    stale["status"] = serde_json::Value::Null;
    stale["channel"] = serde_json::Value::Null;
    std::fs::write(&path, stale.to_string()).unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    let repaired = record(&f, &id);
    assert_eq!(repaired["attempt"], uninterrupted["attempt"]);
    assert_eq!(repaired["core_id"], uninterrupted["core_id"]);
    assert_eq!(repaired["input_started"], uninterrupted["input_started"]);

    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    f.core_turn(&id).await;

    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
}

#[tokio::test]
async fn ukr6_a_terminal_with_no_owner_record_keeps_its_inbox_over_a_reopen() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    let before = record(&f, &id);
    std::fs::remove_file(f.dir.path().join("owners").join(format!("{id}.json"))).unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    let after = record(&f, &id);
    assert_eq!(after["core_id"], before["core_id"]);
    assert_eq!(after["inbox"], before["inbox"]);
}

#[tokio::test]
async fn ukr7_a_first_order_in_the_launch_is_matched_after_a_reopen() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, Some("build it")).await.unwrap().base.id;
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute("UPDATE nodes SET engine = 'opencode' WHERE id = ?1", [&id])
        .unwrap();
    let state = async |f: &Fixture| {
        let read = f.call("agent.instructions", json!({"id": id})).await;
        read.unwrap()["deliveries"][0]["state"].clone()
    };

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);
    assert_eq!(state(&f).await, "prepared");

    db.execute_batch(
        "CREATE TRIGGER busy BEFORE UPDATE ON instruction_deliveries
         BEGIN SELECT RAISE(ABORT, 'database is locked'); END",
    )
    .unwrap();
    let unread = json!({"id": id, "attempt": "1", "payload": {"hook_event_name": "PreToolUse"}});
    f.call("agent.signal", unread).await.unwrap_err();
    assert_eq!(state(&f).await, "prepared", "the refused write moved it");
    db.execute_batch("DROP TRIGGER busy").unwrap();

    ack(&f, &id, "startup").await;
    assert_eq!(state(&f).await, "submitted");
}

#[tokio::test]
async fn a5717d_a_first_order_opens_the_input_after_a_crash_in_the_start() {
    for (order, admitted) in [(Some("build it"), true), (None, false)] {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, order).await.unwrap().base.id;
        let path = f.dir.path().join("owners").join(format!("{id}.json"));
        let mut stored = record(&f, &id);
        stored["input_started"] = false.into();
        std::fs::write(&path, stored.to_string()).unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);
        assert_eq!(f.agents.input_started(&id).await, admitted);
    }
}

#[tokio::test]
async fn a8473l_a_saved_starting_status_resolves_to_idle_on_reattach() {
    let f = Fixture::running(LAUNCHES);
    let id = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &id, "startup").await;
    let path = f.dir.path().join("owners").join(format!("{id}.json"));
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["status"]["kind"] = "working".into();
    stored["status"]["label"] = "starting".into();
    stored["channel"] = serde_json::Value::Null;
    std::fs::write(&path, stored.to_string()).unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    f.core_turn(&id).await;

    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert_ne!(node.channel(), Some(contracts::agent::Channel::Pending));
}

#[tokio::test]
async fn ap12_a_reopen_shows_error_for_an_agent_that_can_never_be_resumed() {
    let f = Fixture::running(LAUNCHES);
    let resumable = f.spawn(None, None).await.unwrap().base.id;
    ack(&f, &resumable, "startup").await;
    let never = f.spawn(None, None).await.unwrap().base.id;
    let cut = f.spawn(None, None).await.unwrap().base.id;
    for id in [&resumable, &never, &cut] {
        let tree = f.tree().await;
        let terminal = tree.iter().find(|n| n.id == *id).unwrap().terminal_id();
        f.terminals.kill(&terminal.unwrap()).await.unwrap();
    }
    rusqlite::Connection::open(f.dir.path().join("agents.db"))
        .unwrap()
        .execute("UPDATE nodes SET attempt = 0 WHERE id = ?1", [&cut])
        .unwrap();

    let f = f.reopen_over_core();
    assert!(f.agents.reattach_owners().await.is_empty());

    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &resumable).kind, Kind::Done);
    assert_eq!(status_of(&tree, &never).kind, Kind::Error);
    assert_eq!(status_of(&tree, &cut).kind, Kind::Error, "no Attempt began");
    f.call("agent.resume", json!({"id": never}))
        .await
        .unwrap_err();
}
