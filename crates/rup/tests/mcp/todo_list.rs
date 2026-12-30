use super::*;

async fn filled(user: &Client, open: u32, done: u32) {
    for n in 0..open + done {
        let todo = user
            .request("todo.create", json!({ "title": format!("todo {n}") }))
            .await
            .unwrap();
        if n >= open {
            user.request("todo.complete", json!({ "id": todo["id"] }))
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn m11326a_a_bare_todo_list_is_open_todos_and_bounded() {
    let project = start_daemon();
    let db = rusqlite::Connection::open(project.dir.path().join(".roundup/project.db")).unwrap();
    db.execute(
        "WITH RECURSIVE n(id) AS (SELECT 1 UNION ALL SELECT id+1 FROM n WHERE id < 10000)
         INSERT INTO todos(title, body, created_at, updated_at, done, pos)
         SELECT 'todo ' || (id-1), '', unixepoch()*1000, unixepoch()*1000, id > 5000, id FROM n",
        [],
    )
    .unwrap();
    let shim = spawn_shim(&project.socket, "a1").await;

    let result = shim.call("todo_list", json!({})).await;

    assert_eq!(result.is_error, Some(false));
    let raw = result.content[0].as_text().unwrap().text.clone();
    assert!(raw.len() < 25_000, "{} characters", raw.len());
    let listed = text(&result);
    assert_eq!(listed["total"], 5000);
    assert_eq!(listed["truncated"], true);
    let todos = listed["todos"].as_array().unwrap();
    assert_eq!(todos.len(), 50);
    assert!(todos.iter().all(|todo| todo["done"] == false));
    let note = listed["note"].as_str().unwrap();
    assert!(
        ["owner", "done", "limit"]
            .iter()
            .all(|name| note.contains(name)),
        "{note}"
    );
}

#[tokio::test]
async fn m11326a_owner_done_and_limit_filter_the_list() {
    let project = start_daemon();
    let user = client_as(&project.socket, Actor::user()).await;
    let you = json!({ "kind": "user", "id": "you", "parent": null });
    let mut ids = Vec::new();
    for (title, owner) in [
        ("a", Some(&you)),
        ("b", None),
        ("c", Some(&you)),
        ("d", None),
    ] {
        let todo = user
            .request("todo.create", json!({ "title": title, "owner": owner }))
            .await
            .unwrap();
        ids.push(todo["id"].clone());
    }
    user.request("todo.complete", json!({ "id": ids[2] }))
        .await
        .unwrap();
    let shim = spawn_shim(&project.socket, "a1").await;
    let listed = |listed: &Value| -> Vec<Value> {
        listed["todos"]
            .as_array()
            .unwrap()
            .iter()
            .map(|todo| todo["id"].clone())
            .collect()
    };

    let yours = text(&shim.call("todo_list", json!({ "owner": you })).await);
    let yours_done = text(
        &shim
            .call("todo_list", json!({ "owner": you, "done": true }))
            .await,
    );
    let mine = text(&shim.call("todo_list", json!({ "owner": "me" })).await);
    let one = text(&shim.call("todo_list", json!({ "limit": 1 })).await);

    assert_eq!(listed(&yours), [ids[0].clone()]);
    assert_eq!(listed(&yours_done), [ids[2].clone()]);
    assert_eq!(listed(&mine), Vec::<Value>::new());
    assert_eq!(
        (one["total"].clone(), one["truncated"].clone()),
        (json!(3), json!(true))
    );
    assert_eq!(listed(&one).len(), 1);
    for limit in [0, 501] {
        let refused = shim.call("todo_list", json!({ "limit": limit })).await;
        assert_eq!(refused.is_error, Some(true), "{limit}");
        assert!(error_text(&refused).contains("limit"), "{limit}");
    }
}

#[tokio::test]
async fn m11326a_a_null_todo_list_is_the_apps_unchanged_reply() {
    let project = start_daemon();
    let user = client_as(&project.socket, Actor::user()).await;
    filled(&user, 1, 1).await;

    let listed = user.request("todo.list", Value::Null).await.unwrap();

    let rows = listed.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["done"], false);
    assert_eq!(rows[1]["done"], true);
}

#[tokio::test]
async fn m11326b_the_wake_text_names_ids_as_required() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;

    let tools = shim.client.list_all_tools().await.unwrap();

    let wake = tools.iter().find(|tool| tool.name == "agent_wake").unwrap();
    assert!(
        wake.description
            .as_deref()
            .unwrap()
            .contains("`ids`, required")
    );
    assert_eq!(wake.input_schema["required"], json!(["ids"]));
}

#[tokio::test]
async fn ta11488_a_search_naming_an_agent_says_to_pass_the_terminal_id() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;
    let arguments = [
        (
            "terminal_search",
            json!({ "agent": "Held Message App PR", "pattern": "1c900f9" }),
        ),
        ("terminal_read", json!({ "agent": "Held Message App PR" })),
        ("terminal_screen", json!({ "agent": "Held Message App PR" })),
    ];
    for (tool, arguments) in arguments {
        let result = shim.call(tool, arguments).await;

        assert_eq!(result.is_error, Some(true), "{tool}");
        let body = result.content[0].as_text().unwrap().text.clone();
        assert!(body.contains("missing field `id`"), "{tool}: {body}");
        assert!(body.contains("-32602"), "{tool}: {body}");
        assert!(
            body.contains("`terminal_id`") && body.contains("`rail.tree`"),
            "{tool}: {body}"
        );
        assert_eq!(body.matches("`rail.tree`").count(), 1, "{tool}: {body}");
    }
}

#[tokio::test]
async fn m11487_a_wake_without_ids_fails_naming_ids_as_a_list_with_an_example() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut requests = fake_daemon(
        &socket,
        &["daemon.identify", "agent.channelUp", "rail.tree"],
    );
    let shim = spawn_shim(&socket, "a1").await;

    for arguments in [json!({ "to": "388" }), json!({ "ids": "388" })] {
        let refused = shim.call("agent_wake", arguments.clone()).await;
        let message = error_text(&refused);
        assert!(
            ["ids", "list", "{\\\"ids\\\":[\\\"388\\\"]}"]
                .iter()
                .all(|word| message.contains(word)),
            "{arguments}: {message}"
        );
    }

    drop(shim);
    while let Ok(request) = requests.try_recv() {
        assert_ne!(request["method"], "agent.wake");
    }
}
