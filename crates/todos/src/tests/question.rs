use contracts::extension::TodoEvent;

use super::*;

fn hum() -> Actor {
    Actor {
        kind: ActorKind::Ext,
        id: "ext:hum".into(),
        parent: None,
    }
}

async fn owned_by_hum(h: &Harness) -> u32 {
    let todo = made(h, json!({"title": "t"})).await;
    let id = u32::try_from(todo["id"].as_u64().unwrap()).unwrap();
    h.call("todo.assign", json!({"id": id, "owner": owner_of(&hum())}))
        .await
        .unwrap();
    h.todos.take_notices();
    id
}

async fn ask(h: &Harness, id: u32) -> Result<Value, RpcError> {
    h.call_as(
        hum(),
        "todo.ask",
        json!({"id": id, "text": "Which one?", "choices": ["A", "B"],
               "facts": [{"icon": "scan-eye", "label": "Risk", "value": "low"}]}),
    )
    .await
}

async fn owner(h: &Harness, id: u32) -> Value {
    h.call("todo.get", json!({"id": id})).await.unwrap()["owner"].clone()
}

#[tokio::test]
async fn hu5_ask_posts_a_question_and_makes_the_user_owner() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    let asked = ask(&h, id).await.unwrap();
    assert_eq!(asked["body"], "Which one?");
    assert_eq!(asked["question"]["choices"], json!(["A", "B"]));
    assert_eq!(asked["question"]["facts"][0]["label"], "Risk");
    assert_eq!(asked["question"]["open"], true);
    assert_eq!(owner(&h, id).await, owner_of(&Actor::user()));
    assert!(h.todos.lease(id).unwrap().is_none());
    let thread = h.call("todo.comments", json!({"id": id})).await.unwrap();
    assert_eq!(thread.as_array().unwrap().len(), 1);
    assert!(h.todos.take_notices().is_empty());
}

#[tokio::test]
async fn hu5_ask_by_a_non_holder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    for caller in [agent("a"), Actor::user()] {
        let err = h
            .call_as(caller, "todo.ask", json!({"id": id, "text": "?"}))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN);
    }
    let err = h
        .call_as(
            hum(),
            "todo.ask",
            json!({"id": id, "text": "?", "facts": vec![json!({"icon": "scan-eye", "label": "l", "value": "v"}); 5]}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(owner(&h, id).await, owner_of(&hum()));
    assert!(
        h.call("todo.comments", json!({"id": id}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn hu5_an_answer_returns_the_owner_with_a_new_hold() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    let first = h.todos.lease(id).unwrap().unwrap().hold;
    ask(&h, id).await.unwrap();
    let err = h
        .call("todo.answer", json!({"id": id, "choice": "C"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    h.call("todo.answer", json!({"id": id, "choice": "B"}))
        .await
        .unwrap();
    assert_eq!(owner(&h, id).await, owner_of(&hum()));
    let lease = h.todos.lease(id).unwrap().unwrap();
    assert_ne!(lease.hold, first);
    assert_eq!(lease.handed_by, Actor::user());
    let notices = h.todos.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].event, TodoEvent::Answered);
    assert_eq!(notices[0].answer.as_deref(), Some("B"));
    assert_eq!(notices[0].hold, lease.hold);
    let thread = h.call("todo.comments", json!({"id": id})).await.unwrap();
    assert_eq!(thread[0]["question"]["open"], false);
    assert_eq!(thread[1]["body"], "B");
}

#[tokio::test]
async fn hu5_a_comment_while_the_question_is_open_answers_it() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    ask(&h, id).await.unwrap();
    h.call(
        "todo.comment",
        json!({"id": id, "body": "go with A, but slowly"}),
    )
    .await
    .unwrap();
    assert_eq!(owner(&h, id).await, owner_of(&hum()));
    let notices = h.todos.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].answer.as_deref(), Some("go with A, but slowly"));
    let thread = h.call("todo.comments", json!({"id": id})).await.unwrap();
    assert_eq!(thread.as_array().unwrap().len(), 2);

    h.call("todo.comment", json!({"id": id, "body": "thanks"}))
        .await
        .unwrap();
    assert!(h.todos.take_notices().is_empty());
}

#[tokio::test]
async fn hu5_an_owner_change_closes_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    let hold = h.todos.lease(id).unwrap().unwrap().hold;
    ask(&h, id).await.unwrap();
    h.call_as(
        agent("a"),
        "todo.assign",
        json!({"id": id, "owner": owner_of(&agent("a"))}),
    )
    .await
    .unwrap();
    let notices = h.todos.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].event, TodoEvent::Taken);
    assert_eq!(notices[0].holder, hum());
    assert_eq!(notices[0].hold, hold);
    let thread = h.call("todo.comments", json!({"id": id})).await.unwrap();
    assert_eq!(thread[0]["question"]["open"], false);
}

#[tokio::test]
async fn hu5_a_late_answer_changes_no_owner() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let id = owned_by_hum(&h).await;
    ask(&h, id).await.unwrap();
    h.call_as(
        agent("a"),
        "todo.assign",
        json!({"id": id, "owner": owner_of(&agent("a"))}),
    )
    .await
    .unwrap();
    h.todos.take_notices();
    let err = h
        .call("todo.answer", json!({"id": id, "text": "late"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(owner(&h, id).await, owner_of(&agent("a")));
    assert!(h.todos.lease(id).unwrap().is_none());
    assert!(h.todos.take_notices().is_empty());
}
