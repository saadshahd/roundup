use super::*;

#[tokio::test]
async fn t9432a_create_and_update_set_keep_and_clear_both_fields() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    let bare = made(&h, json!({"title": "t"})).await;
    assert!(bare.get("metric").is_none() && bare.get("kill_on").is_none());
    let bet = made(
        &h,
        json!({"title": "u", "metric": "10 signups", "kill_on": "2027-01-31"}),
    )
    .await;
    assert_eq!(
        (bet["metric"].as_str(), bet["kill_on"].as_str()),
        (Some("10 signups"), Some("2027-01-31"))
    );
    let kept = h
        .call("todo.update", json!({"id": 2, "title": "v"}))
        .await
        .unwrap();
    assert_eq!(kept["metric"], "10 signups");
    let set = h
        .call("todo.update", json!({"id": 1, "kill_on": "2027-02-01"}))
        .await
        .unwrap();
    assert_eq!(set["kill_on"], "2027-02-01");
    assert!(set.get("metric").is_none());
    let cleared = h
        .call("todo.update", json!({"id": 2, "metric": null}))
        .await
        .unwrap();
    assert!(cleared.get("metric").is_none());
    assert_eq!(cleared["kill_on"], "2027-01-31");
}

#[tokio::test]
async fn t9432a_a_bad_metric_or_date_is_invalid_params_and_leaves_no_trace() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path());
    made(&h, json!({"title": "t"})).await;
    h.events();
    let long = "x".repeat(201);
    for (method, params) in [
        ("todo.create", json!({"title": "x", "metric": ""})),
        ("todo.create", json!({"title": "x", "metric": "a\nb"})),
        ("todo.create", json!({"title": "x", "metric": long})),
        (
            "todo.create",
            json!({"title": "x", "kill_on": "2027-02-30"}),
        ),
        ("todo.update", json!({"id": 1, "kill_on": "tomorrow"})),
        ("todo.update", json!({"id": 1, "kill_on": "2027-1-5"})),
    ] {
        let err = h.call(method, params).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }
    assert_eq!(h.events(), Vec::<String>::new());
    assert_eq!(
        h.call("todo.list", Value::Null)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn t9432a_a_change_is_one_history_change_and_a_repeat_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path());
    made(&h, json!({"title": "t"})).await;
    h.events();
    h.call("todo.update", json!({"id": 1, "metric": "m"}))
        .await
        .unwrap();
    assert_eq!(h.events(), ["todo.updated 1"]);
    let before = changes(&h, 1).await["changes"].as_array().unwrap().len();
    h.call("todo.update", json!({"id": 1, "metric": "m"}))
        .await
        .unwrap();
    assert_eq!(h.events(), Vec::<String>::new());
    let after = changes(&h, 1).await;
    assert_eq!(after["changes"].as_array().unwrap().len(), before);
    let last = after["changes"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["after"]["metric"], "m");
    assert!(last["before"].get("metric").is_none());
}

#[tokio::test]
async fn t9432a_the_fields_persist_across_open() {
    let dir = tempfile::tempdir().unwrap();
    {
        let h = Harness::new(dir.path());
        made(
            &h,
            json!({"title": "t", "metric": "m", "kill_on": "2027-01-31"}),
        )
        .await;
    }
    let h = Harness::new(dir.path());
    let todo = h.call("todo.get", json!({"id": 1})).await.unwrap();
    assert_eq!(
        (todo["metric"].as_str(), todo["kill_on"].as_str()),
        (Some("m"), Some("2027-01-31"))
    );
}

#[tokio::test]
async fn t9432b_a_firing_is_once_per_date_and_changes_no_field() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path());
    made(
        &h,
        json!({"title": "t", "metric": "m", "kill_on": "2020-01-01"}),
    )
    .await;
    made(&h, json!({"title": "dateless"})).await;
    let done = made(&h, json!({"title": "done", "kill_on": "2020-01-01"})).await;
    h.call("todo.complete", json!({"id": done["id"]}))
        .await
        .unwrap();
    let kills = h.todos.unfired_kills().unwrap();
    assert_eq!(kills.len(), 1);
    assert_eq!(
        kills[0].body(),
        "[kill date] todo 1: t\nmetric: m\nkill_on: 2020-01-01"
    );
    let before = h.call("todo.get", json!({"id": 1})).await.unwrap();
    let changes_before = changes(&h, 1).await;
    assert!(h.todos.mark_kill_fired(1, "2020-01-01").unwrap());
    assert!(!h.todos.mark_kill_fired(1, "2020-01-01").unwrap());
    assert!(h.todos.unfired_kills().unwrap().is_empty());
    assert_eq!(h.call("todo.get", json!({"id": 1})).await.unwrap(), before);
    assert_eq!(changes(&h, 1).await, changes_before);
    h.call("todo.update", json!({"id": 1, "kill_on": "2020-01-02"}))
        .await
        .unwrap();
    assert_eq!(h.todos.unfired_kills().unwrap().len(), 1);
}
