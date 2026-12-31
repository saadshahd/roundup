#![allow(clippy::disallowed_methods)]
use super::*;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn launcher(project: &Path) -> agents::claude_code::Launcher {
    let fake = project.join("fake-claude");
    std::fs::write(
        &fake,
        "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nwhile read line; do :; done\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    )
}

fn daemon(project: &Path) -> Daemon {
    open(project).0
}

fn watched(project: &Path) -> Daemon {
    let (daemon, watchers) = open(project);
    daemon.watch(watchers);
    daemon
}

fn open(project: &Path) -> (Daemon, crate::Watchers) {
    let data = project.join(".roundup");
    Daemon::open_stores(project, &data, crate::Observers::from_env(), |_| {
        let bus = Bus::new();
        let terminals = Arc::new(terminal::Terminals::open(&data, bus.clone()).unwrap());
        Agents::open_in(
            project,
            &data,
            bus,
            terminals,
            launcher(project),
            agents::worktree::Git::from_env(),
            agents::Quiet::default().shared(),
        )
        .unwrap()
    })
    .unwrap()
}

async fn call(daemon: &Daemon, method: &str, params: Value) -> Result<Value, RpcError> {
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    let mut conn = super::super::Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    daemon.route(&mut conn, method, params).await
}

async fn todo(daemon: &Daemon, title: &str, body: &str) -> u32 {
    let made = call(daemon, "todo.create", json!({"title": title, "body": body}))
        .await
        .unwrap();
    made["id"].as_u64().unwrap() as u32
}

async fn start(daemon: &Daemon, id: u32, start: Value) -> Result<Value, RpcError> {
    call(
        daemon,
        "todo.startWorkstream",
        json!({"id": id, "name": "Ship it", "start": start}),
    )
    .await
}

async fn queue(daemon: &Daemon) -> QueueState {
    serde_json::from_value(call(daemon, "workstream.queue", Value::Null).await.unwrap()).unwrap()
}

fn changes(daemon: &Daemon) -> impl FnMut() -> usize + use<> {
    let mut events = daemon.bus.subscribe();
    move || {
        let mut seen = 0;
        while let Ok(event) = events.try_recv() {
            if matches!(event.data, EventData::WorkstreamQueueChanged) {
                seen += 1;
            }
        }
        seen
    }
}

#[tokio::test]
async fn a3194_the_todo_moves_to_the_new_workstream_and_is_owned_by_its_door() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let id = todo(&daemon, "Ship it", "").await;
    let first = todo(&daemon, "First", "").await;
    let made = start(&daemon, id, json!({"kind": "afterTodo", "todo": first}))
        .await
        .unwrap();
    let ws = made["id"].as_str().unwrap();
    assert_eq!(
        (made["kind"].as_str(), made["name"].as_str()),
        (Some("workstream"), Some("Ship it"))
    );
    assert!(made["attempt"].is_null(), "the Door stays stopped");
    let got = call(&daemon, "todo.get", json!({"id": id})).await.unwrap();
    assert_eq!(got["home"], ws);
    assert_eq!(
        got["owner"],
        json!({"kind": "agent", "id": ws, "parent": null})
    );
    let history = call(&daemon, "todo.getHistory", json!({"id": id}))
        .await
        .unwrap();
    assert!(history["changes"].as_array().unwrap().len() >= 2);
}

#[tokio::test]
async fn a3194_a_refused_call_changes_nothing() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let open = todo(&daemon, "open", "").await;
    let done = todo(&daemon, "done", "").await;
    call(&daemon, "todo.complete", json!({"id": done}))
        .await
        .unwrap();
    let before = call(&daemon, "todo.list", Value::Null).await.unwrap();
    let tree = call(&daemon, "rail.tree", Value::Null).await.unwrap();
    let refused = [
        (done, "w", json!({"kind": "now"}), code::INVALID_PARAMS),
        (99, "w", json!({"kind": "now"}), code::NOT_FOUND),
        (open, "  ", json!({"kind": "now"}), code::INVALID_PARAMS),
        (
            open,
            "w",
            json!({"kind": "afterTodo", "todo": open}),
            code::INVALID_PARAMS,
        ),
        (
            open,
            "w",
            json!({"kind": "afterTodo", "todo": 99}),
            code::NOT_FOUND,
        ),
    ];
    for (id, name, choice, expected) in refused {
        let err = call(
            &daemon,
            "todo.startWorkstream",
            json!({"id": id, "name": name, "start": choice}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, expected, "{id} {name} {choice}");
    }
    assert_eq!(
        call(&daemon, "todo.list", Value::Null).await.unwrap(),
        before
    );
    assert_eq!(call(&daemon, "rail.tree", Value::Null).await.unwrap(), tree);
    assert!(queue(&daemon).await.entries.is_empty());
}

#[tokio::test]
async fn a3194_the_orders_seed_comes_from_the_todo() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let id = todo(&daemon, "Fix the login flow now", "Users get logged out").await;
    let made = start(&daemon, id, json!({"kind": "now"})).await.unwrap();
    assert_eq!(made["work"]["kind"], "work");
    assert_eq!(made["work"]["title"], "Fix the login flow now");
    assert!(
        made["work"]["ask"]
            .as_str()
            .unwrap()
            .contains("Users get logged out")
    );
}

#[tokio::test]
async fn a3195_now_starts_the_door_at_once() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let id = todo(&daemon, "one", "").await;
    let made = start(&daemon, id, json!({"kind": "now"})).await.unwrap();
    assert!(made["terminal_id"].is_string(), "the Door started: {made}");
    assert!(queue(&daemon).await.entries.is_empty());
    daemon.stop_terminals().await.unwrap();
}

#[tokio::test]
async fn a3195_after_todo_starts_nothing_by_itself() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let first = todo(&daemon, "one", "").await;
    let second = todo(&daemon, "two", "").await;
    let made = start(&daemon, second, json!({"kind": "afterTodo", "todo": first}))
        .await
        .unwrap();
    assert!(made["terminal_id"].is_null());
    let state = queue(&daemon).await;
    assert_eq!(
        state
            .entries
            .iter()
            .map(|e| (e.workstream.as_str(), e.start.clone()))
            .collect::<Vec<_>>(),
        [(
            made["id"].as_str().unwrap(),
            StartChoice::AfterTodo { todo: first }
        )]
    );
}

#[tokio::test]
async fn a3195_queued_is_refused() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let id = todo(&daemon, "one", "").await;
    let err = start(&daemon, id, json!({"kind": "queued"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(queue(&daemon).await.entries.is_empty());
}

#[tokio::test]
async fn a3195_dequeue_and_start_now_change_the_queue_once_each() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let ids = queued(&daemon, &[gate, gate, gate]).await;
    let mut seen = changes(&daemon);
    let order = |state: QueueState| {
        state
            .entries
            .into_iter()
            .map(|e| e.workstream)
            .collect::<Vec<_>>()
    };
    call(&daemon, "workstream.dequeue", json!({"workstream": ids[0]}))
        .await
        .unwrap();
    assert_eq!(
        (order(queue(&daemon).await), seen()),
        ([&ids[1], &ids[2]].map(String::clone).to_vec(), 1)
    );
    let started = call(
        &daemon,
        "workstream.startNow",
        json!({"workstream": ids[1]}),
    )
    .await
    .unwrap();
    assert!(started["terminal_id"].is_string());
    assert_eq!(
        (order(queue(&daemon).await), seen()),
        (vec![ids[2].clone()], 1)
    );
    let err = call(&daemon, "workstream.dequeue", json!({"workstream": ids[0]}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
    daemon.stop_terminals().await.unwrap();
}

async fn pass(daemon: &Daemon, todos: &[(u32, bool)], failing: &[&str]) -> Vec<String> {
    let started = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&started);
    let failing: Vec<String> = failing.iter().map(|s| (*s).to_owned()).collect();
    let mut fake = move |id: String| -> Starting<'static> {
        let log = Arc::clone(&log);
        let fail = failing.contains(&id);
        Box::pin(async move {
            if fail {
                return Err(RpcError::conflict("no claude"));
            }
            log.lock().push(id);
            Ok(())
        })
    };
    daemon
        .queuer()
        .pass(&todos.iter().copied().collect(), &mut fake)
        .await
        .unwrap();
    started.lock().clone()
}

async fn queued(daemon: &Daemon, after: &[u32]) -> Vec<String> {
    let mut ids = Vec::new();
    for (i, wait) in after.iter().copied().enumerate() {
        let t = todo(daemon, &format!("t{i}"), "").await;
        let choice = json!({"kind": "afterTodo", "todo": wait});
        ids.push(
            start(daemon, t, choice).await.unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    ids
}

#[tokio::test]
async fn a3196_an_open_todo_blocks_none_behind_it() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let go = todo(&daemon, "go", "").await;
    let ids = queued(&daemon, &[gate, go]).await;
    assert_eq!(
        pass(&daemon, &[(gate, false), (go, true)], &[]).await,
        [ids[1].clone()]
    );
    let left = queue(&daemon).await.entries;
    assert_eq!(left.len(), 1);
    assert_eq!(
        (left[0].workstream.as_str(), &left[0].start),
        (ids[0].as_str(), &StartChoice::AfterTodo { todo: gate })
    );
    assert_eq!(
        pass(&daemon, &[(gate, true), (go, true)], &[]).await,
        [ids[0].clone()]
    );
}

#[tokio::test]
async fn a3196_an_after_todo_entry_starts_when_its_todo_is_done_or_gone() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let ids = queued(&daemon, &[gate]).await;
    assert_eq!(pass(&daemon, &[], &[]).await, [ids[0].clone()]);
    let done = todo(&daemon, "done", "").await;
    let ids = queued(&daemon, &[done]).await;
    assert_eq!(pass(&daemon, &[(done, true)], &[]).await, [ids[0].clone()]);
}

#[tokio::test]
async fn a3196_a_failed_start_keeps_its_place_and_does_not_stop_the_pass() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let go = todo(&daemon, "go", "").await;
    let ids = queued(&daemon, &[go, go]).await;
    let mut seen = changes(&daemon);
    assert_eq!(
        pass(&daemon, &[(go, true)], &[ids[0].as_str()]).await,
        [ids[1].clone()]
    );
    assert_eq!(seen(), 1);
    let left = queue(&daemon).await.entries;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].workstream, ids[0]);
    assert_eq!(
        left[0].failure.as_ref().map(|f| f.code),
        Some(code::CONFLICT)
    );
}

#[tokio::test]
async fn a3196_a_removed_workstream_leaves_the_queue() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let ids = queued(&daemon, &[gate, gate]).await;
    call(&daemon, "rail.remove", json!({"id": ids[0]}))
        .await
        .unwrap();
    let left: Vec<_> = queue(&daemon)
        .await
        .entries
        .into_iter()
        .map(|e| e.workstream)
        .collect();
    assert_eq!(left, [ids[1].clone()]);
}

#[tokio::test]
async fn a3197_the_queue_survives_a_restart_and_start_nothing() {
    let project = tempfile::tempdir().unwrap();
    let ids = {
        let daemon = daemon(project.path());
        let gate = todo(&daemon, "gate", "").await;
        queued(&daemon, &[gate, gate, gate]).await
    };
    let daemon = daemon(project.path());
    let state = queue(&daemon).await;
    assert_eq!(
        state
            .entries
            .iter()
            .map(|e| e.workstream.clone())
            .collect::<Vec<_>>(),
        ids
    );
    let tree = call(&daemon, "rail.tree", Value::Null).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .all(|n| n["terminal_id"].is_null())
    );
}

#[tokio::test]
async fn a3196_a_done_todo_wakes_the_watcher_and_its_entry_starts() {
    let project = tempfile::tempdir().unwrap();
    let daemon = watched(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let ids = queued(&daemon, &[gate]).await;
    let mut events = daemon.bus.subscribe();
    call(&daemon, "todo.complete", json!({"id": gate}))
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let tree = call(&daemon, "rail.tree", Value::Null).await.unwrap();
            let started = tree
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == ids[0] && n["terminal_id"].is_string());
            if started {
                break;
            }
            while !matches!(
                events.recv().await.map(|e| e.data),
                Ok(EventData::RailChanged
                    | EventData::AgentStatus(_)
                    | EventData::WorkstreamQueueChanged)
                    | Err(tokio::sync::broadcast::error::RecvError::Lagged(_))
            ) {}
        }
    })
    .await
    .unwrap();
    assert!(queue(&daemon).await.entries.is_empty());
    daemon.stop_terminals().await.unwrap();
}

#[tokio::test]
async fn a3196b_a_hand_started_door_leaves_the_queue_for_good() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let gate = todo(&daemon, "gate", "").await;
    let ids = queued(&daemon, &[gate]).await;
    let mut seen = changes(&daemon);
    call(&daemon, "rail.startDoor", json!({"id": ids[0]}))
        .await
        .unwrap();
    assert_eq!((queue(&daemon).await.entries.len(), seen()), (0, 1));
    assert!(daemon.agents.queue_entries().await.unwrap().is_empty());
    daemon.stop_terminals().await.unwrap();
}

#[tokio::test]
async fn a3196_a_started_door_is_out_of_the_queue_before_its_start_returns() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon(project.path());
    let go = todo(&daemon, "go", "").await;
    let ids = queued(&daemon, &[go, go]).await;
    let seen = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let (queuer, log) = (daemon.queuer(), Arc::clone(&seen));
    let mut start = move |id: String| -> Starting<'static> {
        let (queuer, log) = (queuer.clone(), Arc::clone(&log));
        Box::pin(async move {
            let door = queuer.start_door(&Actor::user(), &id).await?;
            assert!(door.terminal_id().is_some());
            let waiting = queuer.state().await?.entries;
            log.lock()
                .push(waiting.into_iter().map(|e| e.workstream).collect());
            Ok(())
        })
    };
    daemon
        .queuer()
        .pass(&HashMap::from([(go, true)]), &mut start)
        .await
        .unwrap();
    assert_eq!(*seen.lock(), [vec![ids[1].clone()], Vec::<String>::new()]);
    daemon.stop_terminals().await.unwrap();
}
