use crate::child_run;
use child_run::{BOUND, Run};
use serde_json::{Value, json};

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn stopped_with_note(note: &str) -> (Run, String) {
    let run = Run::start().await;
    let a = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{a}"), "text": note}),
        )
        .await
        .unwrap();
    (run, a)
}

#[tokio::test]
async fn pu2_a_pickup_starts_a_fresh_agent_with_the_work_order_and_the_note() {
    let (run, a) = stopped_with_note("Next step: run the migration").await;
    let before = tree(&run)
        .await
        .iter()
        .find(|n| n["id"] == a)
        .unwrap()
        .clone();
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    let b_id = b["id"].as_str().unwrap().to_owned();
    assert_ne!(b_id, a);
    assert_eq!(b["work"], before["work"]);
    assert_eq!(b["parent"], before["parent"]);
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b_id}))
        .await
        .unwrap()
        .to_string();
    assert!(prompt.contains("Next step: run the migration"), "{prompt}");
    assert!(prompt.contains(&format!("note-{a}")), "{prompt}");
}

#[tokio::test]
async fn pu5_the_first_prompt_carries_the_confirm_and_never_reopen_rules() {
    let (run, a) = stopped_with_note("Decisions: working use sqlite").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b}))
        .await
        .unwrap()
        .to_string();
    assert!(
        prompt.contains("confirm every `working` decision"),
        "{prompt}"
    );
    assert!(
        prompt.contains("Never raise a `settled` decision again"),
        "{prompt}"
    );
}

#[tokio::test]
async fn pu2_the_fresh_agent_takes_the_exited_ones_place() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::timeout(BOUND, async {
        while tree(&run).await.iter().any(|n| n["id"] == a) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(tree(&run).await.iter().any(|n| n["id"] == b));
}

#[tokio::test]
async fn pu2_a_long_note_is_cut_at_32_kb_and_names_the_pad() {
    let (run, a) = stopped_with_note(&"Q".repeat(40 * 1024)).await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b}))
        .await
        .unwrap()
        .to_string();
    let kept = prompt.matches('Q').count();
    assert!(kept > 0 && kept <= 32 * 1024, "{}", prompt.len());
    assert!(prompt.len() <= 8192, "{}", prompt.len());
    assert!(prompt.contains("pad_read"), "the cut names the Pad");
}

#[tokio::test]
async fn pu2_a_door_or_a_running_agent_is_refused() {
    let run = Run::start().await;
    let running = run.child.clone();
    let err = run
        .user
        .request("agent.pickUp", json!({"id": running}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::CONFLICT);
    let err = run
        .user
        .request("agent.pickUp", json!({"id": "nope"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(tree(&run).await.iter().any(|n| n["id"] == running));
}

#[tokio::test]
async fn pu2_the_pickup_argv_has_no_resume() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let launches = run.dir.path().join(format!("launches-{b}.jsonl"));
    let line = tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&launches)
                && let Some(line) = text.lines().next()
            {
                return line.to_owned();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let argv = serde_json::from_str::<Value>(&line).unwrap()["argv"].to_string();
    assert!(!argv.contains("--resume"), "{argv}");
}

#[tokio::test]
async fn pu2_a_failed_start_keeps_the_old_agent() {
    let (run, a) = stopped_with_note("Next step: x").await;
    tokio::time::timeout(BOUND, async {
        loop {
            if tree(&run)
                .await
                .iter()
                .any(|n| n["id"] == a && n["can_pick_up"] == true)
            {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    std::fs::remove_file(run.dir.path().join("claude")).unwrap();
    let before = tree(&run).await;
    let err = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap_err();
    assert!(!err.message.is_empty());
    assert_eq!(tree(&run).await, before);
}

#[tokio::test]
async fn hb2_a_pickup_moves_the_open_todos_of_the_ended_agent_to_the_new_one() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let mut ids = Vec::new();
    for owner in [json!(a), json!("child")] {
        let todo = run
            .user
            .request("todo.create", json!({"title": "t"}))
            .await
            .unwrap();
        run.user
            .request("todo.assign", json!({"id": todo["id"], "owner": owner}))
            .await
            .unwrap();
        ids.push(todo["id"].clone());
    }
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .clone();
    let todos = run.user.request("todo.list", Value::Null).await.unwrap();
    let owner = |id: &Value| {
        todos
            .as_array()
            .unwrap()
            .iter()
            .find(|t| &t["id"] == id)
            .unwrap()["owner"]["id"]
            .clone()
    };
    assert_eq!(owner(&ids[0]), b);
    assert_ne!(owner(&ids[1]), b);
}

struct Handed {
    run: Run,
    door: String,
    a: String,
    todo: Value,
}

async fn ended_with_open_todo() -> Handed {
    let run = Run::start().await;
    let call = |method: &'static str, params: Value| {
        let user = run.user.clone();
        async move { user.request(method, params).await.unwrap() }
    };
    let door = call("rail.createWorkstream", json!({"name": "Ship"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call("rail.startDoor", json!({"id": door})).await;
    let attempt = tree(&run).await.iter().find(|n| n["id"] == door).unwrap()["attempt"].clone();
    call(
        "agent.signal",
        json!({"id": door, "attempt": attempt, "payload": {"hook_event_name": "UserPromptSubmit"}}),
    )
    .await;
    let a = call(
        "agent.spawn",
        json!({"name": "worker", "cwd": run.dir.path(), "parent": door,
            "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let todo = call("todo.create", json!({"title": "t"})).await["id"].clone();
    call(
        "todo.assign",
        json!({"id": todo, "owner": {"kind": "agent", "id": a, "parent": door}}),
    )
    .await;
    call("agent.stop", json!({"id": a})).await;
    call(
        "pad.create",
        json!({"name": format!("note-{a}"), "text": "Next step: finish"}),
    )
    .await;
    Handed { run, door, a, todo }
}

impl Handed {
    async fn tick(&self) {
        for _ in 0..3 {
            self.run
                .user
                .request("todo.create", json!({"title": "pass"}))
                .await
                .unwrap();
        }
    }

    async fn owner(&self) -> Value {
        let todos = self
            .run
            .user
            .request("todo.list", Value::Null)
            .await
            .unwrap();
        todos
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == self.todo)
            .unwrap()["owner"]["id"]
            .clone()
    }

    async fn owning_notes(&self) -> Vec<String> {
        self.run
            .user
            .request("message.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["to"] == self.door.as_str())
            .filter_map(|m| m["body"].as_str())
            .filter(|b| b.starts_with("[ended]") && b.contains("open Todos it owns"))
            .map(str::to_owned)
            .collect()
    }
}

#[tokio::test]
async fn hb5_a_pickup_after_the_ended_note_was_sent_leaves_it_as_sent() {
    let h = ended_with_open_todo().await;
    let sent = tokio::time::timeout(BOUND, async {
        loop {
            h.tick().await;
            let notes = h.owning_notes().await;
            if !notes.is_empty() {
                break notes;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(sent.len(), 1, "{sent:?}");
    let b = h
        .run
        .user
        .request("agent.pickUp", json!({"id": h.a}))
        .await
        .unwrap()["id"]
        .clone();
    assert_eq!(h.owner().await, b);
    h.tick().await;
    assert_eq!(h.owning_notes().await, sent);
}

#[tokio::test]
async fn hb5_a_failed_pickup_keeps_the_todo_and_the_pending_ended_note() {
    let h = ended_with_open_todo().await;
    std::fs::remove_file(h.run.dir.path().join("claude")).unwrap();
    h.run
        .user
        .request("agent.pickUp", json!({"id": h.a}))
        .await
        .unwrap_err();
    assert_eq!(h.owner().await, json!(h.a));
    h.tick().await;
    assert_eq!(h.owning_notes().await.len(), 1);
}

#[tokio::test]
async fn pu12_a_pickup_on_the_same_engine_keeps_model_and_effort() {
    let (run, a) = stopped_with_note("Next step: go").await;
    let before = tree(&run)
        .await
        .iter()
        .find(|n| n["id"] == a)
        .unwrap()
        .clone();
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    assert_eq!(b["engine"], before["engine"]);
    assert_eq!(b["model"], before["model"]);
    assert_eq!(b["effort"], before["effort"]);
}
