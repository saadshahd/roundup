use super::tests::{TestShim, serve_in_background};
use super::*;
use serde_json::json;

pub(super) async fn reply_fixture(
    door: bool,
) -> (
    tempfile::TempDir,
    TestShim,
    rpc::Client,
    std::sync::Arc<crate::ReplyState>,
) {
    let (dir, socket, user, state) = crate::reply_project(door).await;
    let (client, server) = tokio::io::duplex(65536);
    let shim = Shim {
        socket: socket.clone(),
        actor: Actor {
            kind: ActorKind::Agent,
            id: "1".into(),
            parent: None,
        },
        tools: offers(door).into(),
        reported: Default::default(),
        listed: AtomicBool::new(false),
    };
    serve_in_background(shim, server);
    let shim = TestShim {
        client: ().serve(client).await.unwrap(),
    };
    (dir, shim, user, state)
}

impl TestShim {
    pub(super) async fn value(&self, tool: &str, arguments: Value) -> Value {
        let result = self.call(tool, arguments).await;
        assert_ne!(result.is_error, Some(true), "{tool}: {result:?}");
        let text = result.content[0].as_text().unwrap();
        serde_json::from_str(&text.text).unwrap_or_else(|_| panic!("{tool}: {}", text.text))
    }
}

#[tokio::test(start_paused = true)]
async fn t4597_an_unowned_reply_is_readable_and_waits_for_idle() {
    for door in [false, true] {
        let (_dir, shim, user, state) = reply_fixture(door).await;
        let offered = shim.client.list_all_tools().await.unwrap();
        let tool = offered.iter().find(|t| t.name == "todo_comments").unwrap();
        assert_eq!(
            Value::Object((*tool.input_schema).clone()),
            serde_json::to_value(schemars::schema_for!(contracts::todo::TodoId)).unwrap()
        );
        let todo = user
            .request("todo.create", json!({"title":"Question"}))
            .await
            .unwrap();
        let id = todo["id"].clone();
        shim.value("todo_comment", json!({"id":id,"body":"Which branch?"}))
            .await;
        user.request("todo.comment", json!({"id":id,"body":"Use main exactly."}))
            .await
            .unwrap();
        let before = user
            .request("todo.comments", json!({"id":id}))
            .await
            .unwrap();
        let thread = shim.value("todo_comments", json!({"id":id})).await;
        assert_eq!(thread, before, "tool reads preserve read state");
        assert_eq!(
            thread[0]["author"],
            json!({"kind":"agent","id":"1","parent":null})
        );
        assert_eq!(thread[0]["body"], "Which branch?");
        assert_eq!(
            thread[1]["author"],
            serde_json::to_value(Actor::user()).unwrap()
        );
        assert_eq!(thread[1]["body"], "Use main exactly.");
        assert_eq!(thread.as_array().unwrap().len(), 2);
        let again = user
            .request("todo.comments", json!({"id":id}))
            .await
            .unwrap();
        assert_eq!(thread, again, "tool reads preserve read state");
        tokio::time::advance(Duration::from_millis(80)).await;
        assert!(state.entries.lock().is_empty());
        assert!(
            user.request("message.list", json!({}))
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .is_empty()
        );
        let delivered = state.written.notified();
        state.status("1", contracts::Kind::Idle);
        tokio::time::advance(Duration::from_millis(80)).await;
        tokio::time::timeout(Duration::from_secs(1), delivered)
            .await
            .unwrap();
        let note_id = {
            let entries = state.entries.lock();
            assert_eq!(entries.len(), 1, "{entries:?}");
            assert_eq!(entries[0].0, "1");
            assert_eq!(entries[0].2, Actor::daemon().id);
            assert_eq!(
                entries[0].3,
                "[todos]\n- Question: new comment from you: Use main exactly. (rup todo get 1)"
            );
            entries[0].1
        };
        let note = shim.value("message_get", json!({"id":note_id})).await;
        assert_eq!(note["kind"], "note");
        assert_eq!(note["to"], "1");
        assert_eq!(*state.terminal_writes.lock(), 0);
    }
}

#[tokio::test]
async fn t4597_both_roles_read_the_surfaces_they_write() {
    for door in [false, true] {
        for surface in ["pad", "message", "deliverable"] {
            let (_dir, shim, user, _state) = reply_fixture(door).await;
            match surface {
                "pad" => {
                    shim.value("pad_create", json!({"name":"notes","text":"question"}))
                        .await;
                    user.request("pad.append", json!({"name":"notes","text":"answer"}))
                        .await
                        .unwrap();
                    let pad = shim.value("pad_read", json!({"name":"notes"})).await;
                    assert_eq!(pad["text"], "questionanswer");
                    assert_eq!(pad["revision"], 2);
                }
                "message" => {
                    let sent = shim
                        .value(
                            "message_send",
                            json!({"to":"you","body":"question","kind":"note"}),
                        )
                        .await;
                    let reply = user
                        .request(
                            "message.send",
                            json!({"to":"1","body":"answer","kind":"note"}),
                        )
                        .await
                        .unwrap();
                    assert_eq!(
                        shim.value("message_get", json!({"id":sent["id"]})).await["body"],
                        "question"
                    );
                    assert_eq!(
                        shim.value("message_get", json!({"id":reply["id"]})).await["body"],
                        "answer"
                    );
                    assert_eq!(
                        shim.value("message_list", json!({}))
                            .await
                            .as_array()
                            .unwrap()
                            .len(),
                        2
                    );
                    let private = user
                        .request(
                            "message.send",
                            json!({"to":"2","body":"private","kind":"note"}),
                        )
                        .await
                        .unwrap();
                    assert_eq!(
                        shim.call("message_get", json!({"id":private["id"]}))
                            .await
                            .is_error,
                        Some(true)
                    );
                }
                _ => {
                    let pad = shim
                        .value("pad_create", json!({"name":"notes","text":"published"}))
                        .await;
                    let record = shim.value("deliverable_publish", json!({"key":"result","title":"Result","target":{"kind":"pad","name":"notes","incarnation":pad["incarnation"],"revision":1}})).await;
                    user.request("pad.append", json!({"name":"notes","text":"later"}))
                        .await
                        .unwrap();
                    let id = json!({"project":record["project"],"id":record["id"]});
                    assert_eq!(shim.value("deliverable_get", id.clone()).await, record);
                    assert_eq!(
                        shim.value("deliverable_list", json!({})).await,
                        json!([record])
                    );
                    let resolved = shim.value("deliverable_resolve", id).await;
                    assert_eq!(resolved["kind"], "retained");
                    assert_eq!(
                        std::fs::read_to_string(resolved["path"].as_str().unwrap()).unwrap(),
                        "published"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn t7708a_mcp_and_rup_carry_the_link() {
    let (_dir, shim, _user, _state) = reply_fixture(false).await;
    let offered = shim.client.list_all_tools().await.unwrap();
    for name in ["todo_create", "todo_update"] {
        let schema = &offered
            .iter()
            .find(|t| t.name == name)
            .unwrap()
            .input_schema;
        assert!(schema["properties"]["pr"].to_string().contains("integer"));
        assert!(
            !schema["required"]
                .as_array()
                .unwrap()
                .contains(&json!("pr"))
        );
    }
    let made = shim
        .value("todo_create", json!({"title":"linked","pr":12}))
        .await;
    assert_eq!(made["pr"], 12);
    let id = made["id"].clone();
    assert_eq!(shim.value("todo_get", json!({"id":id})).await["pr"], 12);
    assert_eq!(
        shim.value("todo_update", json!({"id":id,"pr":null})).await["pr"],
        Value::Null
    );
    assert_eq!(
        shim.value("todo_update", json!({"id":id,"pr":3})).await["pr"],
        3
    );
    let listed = shim.value("todo_list", json!({})).await;
    assert_eq!(listed["todos"].as_array().unwrap().last().unwrap()["pr"], 3);
}

#[tokio::test]
async fn sa11346b_mcp_carries_pr_closes() {
    let (_dir, shim, _user, _state) = reply_fixture(false).await;
    let offered = shim.client.list_all_tools().await.unwrap();
    for name in ["todo_create", "todo_update"] {
        let schema = &offered
            .iter()
            .find(|t| t.name == name)
            .unwrap()
            .input_schema;
        assert!(
            schema["properties"]["pr_closes"]
                .to_string()
                .contains("boolean")
        );
    }
    let made = shim
        .value(
            "todo_create",
            json!({"title":"step","pr":12,"pr_closes":false}),
        )
        .await;
    assert_eq!(made["pr_closes"], false);
    let id = made["id"].clone();
    assert_eq!(
        shim.value("todo_update", json!({"id":id,"pr_closes":true}))
            .await["pr_closes"],
        Value::Null
    );
}
