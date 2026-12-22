use super::*;

#[tokio::test]
async fn re8934b_a_todo_list_carries_no_body() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    made(&h, json!({"title":"big", "body": "x".repeat(1024 * 1024)})).await;
    let listed = h.call("todo.list", json!(null)).await.unwrap();
    let row = &listed[0];
    assert!(row.get("body").is_none() && row.get("text").is_none());
    for field in [
        "id", "title", "done", "blockers", "blocked", "home", "owner", "priority", "pr", "refs",
    ] {
        assert!(row.get(field).is_some(), "{field}");
    }
    assert!(listed.to_string().len() < 1024);
    let got = h.call("todo.get", json!({"id": row["id"]})).await.unwrap();
    assert_eq!(got["body"].as_str().unwrap().len(), 1024 * 1024);
}
