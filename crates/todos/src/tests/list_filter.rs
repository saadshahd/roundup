use super::*;

#[tokio::test]
async fn m11326a_owner_done_and_limit_filter_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    made(&h, json!({"title": "a", "owner": owner_of(&agent("a"))})).await;
    made(&h, json!({"title": "b", "owner": owner_of(&agent("a"))})).await;
    made(&h, json!({"title": "c"})).await;
    h.call("todo.complete", json!({"id": 2})).await.unwrap();
    let ids = |listed: Value| -> Vec<u64> {
        listed
            .as_array()
            .unwrap()
            .iter()
            .map(|todo| todo["id"].as_u64().unwrap())
            .collect()
    };

    let mine = h
        .call("todo.list", json!({"owner": owner_of(&agent("a"))}))
        .await
        .unwrap();
    let open = h.call("todo.list", json!({"done": false})).await.unwrap();
    let finished = h.call("todo.list", json!({"done": true})).await.unwrap();
    let first = h.call("todo.list", json!({"limit": 1})).await.unwrap();

    assert_eq!(ids(mine), [1, 2]);
    assert_eq!(ids(open), [1, 3]);
    assert_eq!(ids(finished), [2]);
    assert_eq!(ids(first), [1]);
    for limit in [0, 501] {
        let refused = h
            .call("todo.list", json!({"limit": limit}))
            .await
            .unwrap_err();
        assert_eq!(refused.code, rpc::code::INVALID_PARAMS, "{limit}");
    }
}
