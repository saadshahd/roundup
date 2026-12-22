use super::*;

fn revision(todo: &Value) -> u64 {
    todo["revision"].as_u64().unwrap()
}

#[tokio::test]
async fn sh4_a_stale_todo_write_is_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let todo = made(&h, json!({"title": "t"})).await;
    assert_eq!(revision(&todo), 1);

    let updated = h
        .call(
            "todo.update",
            json!({"id": 1, "title": "u", "expectedRevision": 1}),
        )
        .await
        .unwrap();
    assert_eq!(revision(&updated), 2);

    for (method, params) in [
        (
            "todo.update",
            json!({"id": 1, "title": "v", "expectedRevision": 1}),
        ),
        ("todo.complete", json!({"id": 1, "expectedRevision": 1})),
        ("todo.reopen", json!({"id": 1, "expectedRevision": 1})),
    ] {
        let refusal = h.call(method, params).await.unwrap_err();
        assert_eq!(refusal.code, code::CONFLICT, "{method}");
        assert!(refusal.message.contains("revision 2"), "{method}");
    }
    let unchanged = h.call("todo.get", json!({"id": 1})).await.unwrap();
    assert_eq!(unchanged["title"], "u");
    assert_eq!(unchanged["done"], false);
    assert_eq!(revision(&unchanged), 2);

    let done = h
        .call("todo.complete", json!({"id": 1, "expectedRevision": 2}))
        .await
        .unwrap();
    assert_eq!(revision(&done), 3);
    let reopened = h.call("todo.reopen", json!({"id": 1})).await.unwrap();
    assert_eq!(revision(&reopened), 4);
    let listed = h.call("todo.list", json!({})).await.unwrap();
    assert_eq!(revision(&listed[0]), 4);
}
