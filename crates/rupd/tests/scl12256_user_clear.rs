use crate::clear_door::{BOUND, Run, reasons};
use rpc::Client;
use serde_json::{Value, json};

struct Scene {
    go: Vec<String>,
    asking: String,
    owner: String,
}

async fn scene(run: &Run) -> Scene {
    let a = run.agent("a").await;
    let b = run.agent("b").await;
    let c = run.agent("c").await;
    let asking = run.agent("asking").await;
    run.asks(&asking).await;
    let owner = run.agent("owner").await;
    run.call(
        "todo.create",
        json!({"title": "mine", "owner": {"kind": "agent", "id": owner, "parent": run.door}}),
    )
    .await;
    Scene {
        go: vec![a, b, c],
        asking,
        owner,
    }
}

async fn acts_told(run: &Run, scene: &Scene) {
    let told = async {
        loop {
            let tree = run.call("rail.tree", Value::Null).await;
            let may = |id: &String| {
                let rows = tree.as_array().unwrap();
                rows.iter()
                    .any(|n| n["id"] == id.as_str() && n["can_call_it_a_day"] == true)
            };
            let owner_was_sent_its_todo = !run.node(&scene.owner).await["inbox"].is_null();
            if scene.go.iter().chain([&scene.owner]).all(may)
                && !may(&scene.asking)
                && owner_was_sent_its_todo
            {
                return;
            }
            tokio::task::yield_now().await;
        }
    };
    rupd::test_support::within("the acts to reach the Rail", BOUND, told).await;
}

async fn user_call(run: &Run, preview: bool, agents: &[&str]) -> Value {
    run.call(
        "workstream.clear_finished",
        json!({"id": run.door, "agents": agents, "preview": preview}),
    )
    .await
}

fn ids(result: &Value, key: &str) -> Vec<String> {
    result[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

fn names(scene: &Scene) -> Vec<&str> {
    scene
        .go
        .iter()
        .chain([&scene.asking, &scene.owner])
        .map(String::as_str)
        .collect()
}

async fn agent_client(run: &Run, id: &str) -> Client {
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

#[tokio::test(flavor = "multi_thread")]
async fn scl12256a_another_agents_call_is_forbidden() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let other = agent_client(&run, &s.go[0]).await;
    for agents in [json!([]), json!([s.go[1]])] {
        let err = other
            .request(
                "workstream.clear_finished",
                json!({"id": run.door, "agents": agents}),
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("-32002"), "{err}");
    }
    assert!(run.rail_ids().await.contains(&s.go[1]));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256b_a_preview_names_who_goes_and_who_stays_and_changes_nothing() {
    let run = Run::start().await;
    let s = scene(&run).await;
    acts_told(&run, &s).await;
    let before = run.call("rail.tree", Value::Null).await;
    let preview = user_call(&run, true, &names(&s)).await;
    assert_eq!(ids(&preview, "cleared"), s.go);
    assert_eq!(
        reasons(&preview),
        [
            ("asking".to_owned(), "asking".to_owned()),
            ("owner".to_owned(), "open_todo".to_owned()),
        ]
    );
    assert_eq!(run.call("rail.tree", Value::Null).await, before);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256c_an_agent_that_started_asking_after_the_preview_is_kept() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let preview = user_call(&run, true, &names(&s)).await;
    assert_eq!(ids(&preview, "cleared").len(), 3);
    run.asks(&s.go[2]).await;
    let result = user_call(&run, false, &names(&s)).await;
    assert_eq!(ids(&result, "cleared"), s.go[..2]);
    assert!(
        reasons(&result).contains(&("c".to_owned(), "asking".to_owned())),
        "{result}"
    );
    let rail = run.rail_ids().await;
    assert!(rail.contains(&s.go[2]) && !rail.contains(&s.go[0]));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256d_an_open_wake_or_an_unanswered_question_keeps_the_agent() {
    let run = Run::start().await;
    let waiter = run.agent("waiter").await;
    let asker = run.agent("asker").await;
    let target = run.agent("target").await;
    let busy = run.agent("busy").await;
    run.signal(
        &busy,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}),
    )
    .await;
    agent_client(&run, &waiter)
        .await
        .request("agent.wake", json!({"ids": [busy]}))
        .await
        .unwrap();
    agent_client(&run, &asker)
        .await
        .request(
            "message.send",
            json!({"to": target, "kind": "question", "body": "ready?"}),
        )
        .await
        .unwrap();
    rupd::test_support::within("the Rail to show the asker blocked", BOUND, async {
        while run.node(&asker).await["status"]["kind"] != "blocked" {
            tokio::task::yield_now().await;
        }
    })
    .await;
    let preview = user_call(&run, true, &[&waiter, &asker, &target]).await;
    assert_eq!(ids(&preview, "cleared"), std::slice::from_ref(&target));
    assert_eq!(
        reasons(&preview),
        [
            ("waiter".to_owned(), "waiting".to_owned()),
            ("asker".to_owned(), "waiting".to_owned()),
        ]
    );
    let door = run
        .door_client
        .request(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": [waiter, asker]}),
        )
        .await
        .unwrap();
    assert_eq!(reasons(&door), reasons(&preview));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256e_the_users_clear_keeps_an_agent_that_owns_an_open_todo() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let user = user_call(&run, true, &[&s.owner]).await;
    assert_eq!(
        reasons(&user),
        [("owner".to_owned(), "open_todo".to_owned())]
    );
    let door = run.clear(&[&s.owner], &[]).await;
    assert_eq!(ids(&door, "cleared"), std::slice::from_ref(&s.owner));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256f_the_users_clear_touches_no_todo_no_pad_and_not_the_door() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let done = run.todo("done", true).await;
    run.pad("notes").await;
    let todos = run.todo_ids().await;
    let result = run
        .call(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": [s.go[0], run.door], "todos": [done]}),
        )
        .await;
    assert_eq!(ids(&result, "cleared"), [s.go[0].clone()]);
    assert_eq!(
        reasons(&result),
        [("Ship".to_owned(), "not_in_workstream".to_owned())]
    );
    assert_eq!(run.todo_ids().await, todos);
    assert!(run.rail_ids().await.contains(&run.door));
    assert_eq!(
        run.call("pad.read", json!({"name": "notes"})).await["name"],
        "notes"
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12256g_rail_restore_returns_every_agent_the_user_cleared() {
    let run = Run::start().await;
    let project = run.removal_project().await;
    let s = scene(&run).await;
    let result = user_call(&run, false, &names(&s)).await;
    let rail = run.rail_ids().await;
    assert!(s.go.iter().all(|id| !rail.contains(id)));
    let operation = result["operation"].as_str().unwrap();
    run.call(
        "rail.restore",
        json!({"project": project, "operation": format!("{operation}-agents")}),
    )
    .await;
    let rail = run.rail_ids().await;
    assert!(s.go.iter().all(|id| rail.contains(id)));
    run.finish().await;
}

async fn ask_the_door(run: &Run, asker: &str) -> Value {
    let question = agent_client(run, asker)
        .await
        .request(
            "message.send",
            json!({"to": run.door, "kind": "question", "body": "which way?"}),
        )
        .await
        .unwrap();
    rupd::test_support::within("the Rail to show the asker blocked", BOUND, async {
        while run.node(asker).await["status"]["kind"] != "blocked" {
            tokio::task::yield_now().await;
        }
    })
    .await;
    question
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12349a_an_unanswered_question_to_the_door_keeps_the_agent_on_the_users_call() {
    let run = Run::start().await;
    let asker = run.agent("asker").await;
    ask_the_door(&run, &asker).await;
    let waiting = [("asker".to_owned(), "waiting".to_owned())];
    let preview = user_call(&run, true, &[&asker]).await;
    assert_eq!(reasons(&preview), waiting);
    let cleared = user_call(&run, false, &[&asker]).await;
    assert_eq!(reasons(&cleared), waiting);
    assert!(ids(&cleared, "cleared").is_empty());
    assert!(run.rail_ids().await.contains(&asker));
    let door = run
        .door_client
        .request(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": [asker]}),
        )
        .await
        .unwrap();
    assert_eq!(reasons(&door), waiting);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl12349b_an_answered_question_to_the_door_holds_nothing() {
    let run = Run::start().await;
    let asker = run.agent("asker").await;
    let question = ask_the_door(&run, &asker).await;
    run.door_client
        .request(
            "message.send",
            json!({"to": asker, "kind": "note", "body": "left", "replyTo": question["id"]}),
        )
        .await
        .unwrap();
    run.turn(&asker).await;
    let preview = user_call(&run, true, &[&asker]).await;
    assert!(reasons(&preview).is_empty(), "{preview}");
    assert_eq!(ids(&preview, "cleared"), std::slice::from_ref(&asker));
    run.finish().await;
}
