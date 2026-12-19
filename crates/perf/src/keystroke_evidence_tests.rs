use super::*;

#[tokio::test]
async fn r10921a_collection_evidence_says_whether_the_socket_exists() {
    let dir = tempfile::tempdir().unwrap();
    let saved = |dir: &Path| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join("collection.json")).unwrap()).unwrap()
    };
    let never = dir.path().join("roundup-1.sock");
    collect_report(
        &never,
        "PERF ",
        Duration::from_millis(200),
        Some(dir.path()),
    )
    .await
    .unwrap_err();
    let first = saved(dir.path());
    assert_eq!(first["socket_existed"], false);
    assert!(first["attempts"].as_u64().unwrap() >= 2);
    assert_eq!(first["sockets_found"], serde_json::json!([]));

    let late = dir.path().join("roundup-2.sock");
    let made = late.clone();
    let create = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(120)).await;
        tokio::net::UnixListener::bind(made).unwrap()
    });
    let _other = tokio::net::UnixListener::bind(dir.path().join("roundup-9.sock")).unwrap();
    collect_report(&late, "PERF ", Duration::from_millis(500), Some(dir.path()))
        .await
        .unwrap_err();
    let _listener = create.await.unwrap();
    let second = saved(dir.path());
    assert_eq!(second["socket_existed"], true);
    assert!(second["attempts"].as_u64().unwrap() >= 2);
    assert_eq!(
        second["sockets_found"],
        serde_json::json!(["roundup-2.sock", "roundup-9.sock"])
    );
}
