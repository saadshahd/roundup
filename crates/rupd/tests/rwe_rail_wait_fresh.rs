use crate::clear_door::{BOUND, Run};
use contracts::EventData;
use contracts::agent::RailNode;
use rpc::Client;
use serde_json::{Value, json};
use std::time::Duration;

const QUIET: Duration = Duration::from_millis(200);

async fn waits_of(run: &Run, id: &str) -> Vec<String> {
    let nodes: Vec<RailNode> =
        serde_json::from_value(run.call("rail.tree", Value::Null).await).unwrap();
    nodes
        .into_iter()
        .find(|n| n.id == id)
        .and_then(|n| {
            n.door()
                .map(|d| d.waits.iter().map(|w| w.name.clone()).collect())
        })
        .unwrap_or_default()
}

async fn subscribed(run: &Run) -> Client {
    let sub = Client::connect(&run.dir.path().join("rupd.sock"))
        .await
        .unwrap();
    sub.request("events.subscribe", Value::Null).await.unwrap();
    sub
}

async fn as_agent(run: &Run, id: &str) -> Client {
    let client = Client::connect(&run.dir.path().join("rupd.sock"))
        .await
        .unwrap();
    client
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": id, "parent": run.door}}),
        )
        .await
        .unwrap();
    client
}

async fn working(run: &Run, name: &str) -> String {
    let node = run
        .call(
            "agent.spawn",
            json!({"name": name, "parent": run.door, "cwd": run.dir.path()}),
        )
        .await;
    let id = node["id"].as_str().unwrap().to_owned();
    run.signal(
        &id,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}),
    )
    .await;
    id
}

async fn todo(agent: &Client, title: &str) -> u32 {
    agent
        .request("todo.create", json!({"title": title}))
        .await
        .unwrap()["id"]
        .as_u64()
        .unwrap() as u32
}

async fn until_waits(run: &Run, sub: &mut Client, id: &str, want: &[&str]) {
    tokio::time::timeout(BOUND, async {
        while waits_of(run, id).await != want {
            sub.next_event().await.expect("event stream stayed open");
        }
    })
    .await
    .expect("the Rail reached the waits");
}

async fn rail_changes(sub: &mut Client, expected: usize) -> usize {
    let mut seen = 0;
    while seen < expected {
        let event = tokio::time::timeout(BOUND, sub.next_event())
            .await
            .expect("a rail.changed arrived")
            .expect("event stream stayed open");
        if matches!(event.data, EventData::RailChanged) {
            seen += 1;
        }
    }
    while let Ok(Some(event)) = tokio::time::timeout(QUIET, sub.next_event()).await {
        if matches!(event.data, EventData::RailChanged) {
            seen += 1;
        }
    }
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn rwe1_each_cause_of_a_wait_change_sends_one_rail_changed_and_lists_the_new_waits() {
    let run = Run::start().await;
    let mut sub = subscribed(&run).await;
    let rows: [(&str, &str, bool, &[&str]); 7] = [
        ("add", "set", true, &["#1"]),
        ("remove", "clear", true, &[]),
        ("complete", "complete", true, &[]),
        ("reopen", "reopen", true, &["#1"]),
        ("delete blocker", "delete_blocker", true, &[]),
        ("delete blocked", "delete_blocked", true, &[]),
        ("no change", "retitle", false, &["#1"]),
    ];
    for (n, (name, cause, changes, after)) in rows.into_iter().enumerate() {
        let id = working(&run, &format!("agent{n}")).await;
        let agent = as_agent(&run, &id).await;
        let blocker = todo(&agent, "blocker").await;
        let blocked = todo(&agent, "blocked").await;
        let listed = format!("#{blocker}");
        let after: Vec<String> = after.iter().map(|_| listed.clone()).collect();
        let pre: &[&str] = match cause {
            "set" => &[],
            _ => &[listed.as_str()],
        };
        let setup = if cause == "set" {
            None
        } else {
            Some(json!({"id": blocked, "blockers": [blocker]}))
        };
        if let Some(params) = setup {
            agent.request("todo.setBlockers", params).await.unwrap();
        }
        let pre = if cause == "reopen" {
            agent
                .request("todo.complete", json!({"id": blocker}))
                .await
                .unwrap();
            &[][..]
        } else {
            pre
        };
        until_waits(&run, &mut sub, &id, pre).await;
        rail_changes(&mut sub, 0).await;
        match cause {
            "set" => agent.request(
                "todo.setBlockers",
                json!({"id": blocked, "blockers": [blocker]}),
            ),
            "clear" => agent.request("todo.setBlockers", json!({"id": blocked, "blockers": []})),
            "complete" => agent.request("todo.complete", json!({"id": blocker})),
            "reopen" => agent.request("todo.reopen", json!({"id": blocker})),
            "delete_blocker" => agent.request(
                "todo.delete",
                json!({"ids": [blocker], "operation": format!("rwe-{n}")}),
            ),
            "delete_blocked" => agent.request(
                "todo.delete",
                json!({"ids": [blocked], "operation": format!("rwe-{n}")}),
            ),
            _ => agent.request("todo.update", json!({"id": blocker, "title": "renamed"})),
        }
        .await
        .unwrap();
        let sent = rail_changes(&mut sub, usize::from(changes)).await;
        assert_eq!(sent, usize::from(changes), "{name}: rail.changed count");
        assert_eq!(waits_of(&run, &id).await, after, "{name}: next rail.tree");
    }
    other_causes(&run, &mut sub).await;
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rwe3_an_idle_rail_makes_no_rail_tree_call() {
    let run = Run::start().await;
    let id = working(&run, "idle").await;
    let mut sub = subscribed(&run).await;
    while tokio::time::timeout(QUIET, sub.next_event()).await.is_ok() {}
    waits_of(&run, &id).await;
    let calls = || {
        rpc::busy::snapshot()
            .into_iter()
            .find(|row| row.name == "rail.tree")
            .map_or(0, |row| row.calls)
    };
    let before = calls();
    let _ = tokio::time::timeout(QUIET, sub.next_event()).await;
    assert_eq!(calls(), before);
    run.finish().await;
}

async fn settled_after(run: &Run, sub: &mut Client, id: &str, name: &str, want: &[&str]) {
    let sent = rail_changes(sub, 1).await;
    assert_eq!(sent, 1, "{name}: rail.changed count");
    assert_eq!(waits_of(run, id).await, want, "{name}: next rail.tree");
}

async fn other_causes(run: &Run, sub: &mut Client) {
    let owner = working(run, "owner").await;
    let to_owner = as_agent(run, &owner).await;
    let blocker = todo(&to_owner, "blocker").await;
    let blocked = todo(&to_owner, "blocked").await;
    to_owner
        .request(
            "todo.setBlockers",
            json!({"id": blocked, "blockers": [blocker]}),
        )
        .await
        .unwrap();
    let listed = format!("#{blocker}");
    until_waits(run, sub, &owner, &[listed.as_str()]).await;
    rail_changes(sub, 0).await;
    let heir = working(run, "heir").await;
    to_owner
        .request("todo.assign", json!({"id": blocked, "owner": "heir"}))
        .await
        .unwrap();
    rail_changes(sub, 0).await;
    let moved = [waits_of(run, &owner).await, waits_of(run, &heir).await];
    assert_eq!(
        moved,
        [vec![], vec![listed.clone()]],
        "move: next rail.tree"
    );

    let waiter = working(run, "waiter").await;
    let target = working(run, "target").await;
    let as_waiter = as_agent(run, &waiter).await;
    let as_target = as_agent(run, &target).await;
    rail_changes(sub, 0).await;

    as_waiter
        .request("agent.wake", json!({"ids": [target]}))
        .await
        .unwrap();
    settled_after(run, sub, &waiter, "wake opened", &["target"]).await;
    run.signal(&target, json!({"hook_event_name": "Stop"}))
        .await;
    settled_after(run, sub, &waiter, "wake fired", &[]).await;
    run.signal(
        &target,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "again"}),
    )
    .await;
    rail_changes(sub, 0).await;
    let wake = as_waiter
        .request("agent.wake", json!({"ids": [target]}))
        .await
        .unwrap();
    settled_after(run, sub, &waiter, "wake reopened", &["target"]).await;
    run.call(
        "agent.wait_end",
        json!({"id": waiter, "wait": format!("wake:{}", wake["id"])}),
    )
    .await;
    settled_after(run, sub, &waiter, "wake ended", &[]).await;

    as_waiter
        .request(
            "message.send",
            json!({"to": "target", "kind": "question", "body": "which?"}),
        )
        .await
        .unwrap();
    settled_after(run, sub, &waiter, "ask sent", &["target"]).await;
    as_target
        .request(
            "message.send",
            json!({"to": "waiter", "kind": "note", "body": "this one"}),
        )
        .await
        .unwrap();
    settled_after(run, sub, &waiter, "ask answered", &[]).await;
    let asked = as_waiter
        .request(
            "message.send",
            json!({"to": "target", "kind": "question", "body": "again?"}),
        )
        .await
        .unwrap();
    settled_after(run, sub, &waiter, "ask sent again", &["target"]).await;
    run.call(
        "agent.wait_end",
        json!({"id": waiter, "wait": format!("ask:{}", asked["id"])}),
    )
    .await;
    settled_after(run, sub, &waiter, "ask ended", &[]).await;

    run.signal(
        &waiter,
        json!({"hook_event_name": "SubagentStart", "agent_id": "C"}),
    )
    .await;
    run.signal(&waiter, json!({"hook_event_name": "Stop"}))
        .await;
    settled_after(
        run,
        sub,
        &waiter,
        "background Agent started",
        &["1 background Agent"],
    )
    .await;
    run.signal(
        &waiter,
        json!({"hook_event_name": "SubagentStop", "agent_id": "C"}),
    )
    .await;
    settled_after(run, sub, &waiter, "background Agent finished", &[]).await;

    std::fs::write(run.dir.path().join("bg-shell"), "").unwrap();
    let runner = working(run, "runner").await;
    rail_changes(sub, 0).await;
    run.signal(&runner, json!({"hook_event_name": "Stop"}))
        .await;
    settled_after(run, sub, &runner, "background shell started", &["shell"]).await;
    std::process::Command::new("sh")
        .args([
            "-c",
            "for p in $(pgrep -f [s]hell-snapshots/rwe.sh); do pkill -P $p; kill $p; done",
        ])
        .status()
        .unwrap();
    settled_after(run, sub, &runner, "background shell finished", &[]).await;
}
