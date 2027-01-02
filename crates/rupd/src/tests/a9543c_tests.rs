use super::*;

#[tokio::test]
async fn a9543c_a_part_a_dead_daemon_left_queued_is_taken_up_when_the_next_one_opens() {
    let dir = tempfile::tempdir().unwrap();
    drop(daemon_in(dir.path()));
    let part = serde_json::json!({"kind":"routed","workstream":"404"}).to_string();
    let store = storage::connect(dir.path()).unwrap();
    store
        .execute("INSERT INTO asks (id,text,at) VALUES ('a','go on',1)", [])
        .unwrap();
    store
        .execute(
            "INSERT INTO ask_parts (ask,ord,text,placement,state) VALUES ('a',0,'go on',?,'queued')",
            [part],
        )
        .unwrap();
    drop(store);
    let daemon = daemon_in(dir.path());
    let mut events = daemon.bus.subscribe();
    daemon.reattach_owners().await.unwrap();
    let state = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            if let contracts::EventData::AskChanged { ask } = events.recv().await.unwrap().data {
                break ask.parts[0].reason.clone();
            }
        }
    })
    .await
    .expect("the queued part stayed queued");
    assert_eq!(state.as_deref(), Some("the Workstream was removed"));
}
