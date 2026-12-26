use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

#[tokio::test]
async fn a8473p_a_report_is_applied_at_once_with_no_file_watch() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    let listener = UnixListener::bind(&socket).unwrap();
    let queue = rpc::spool::queue(&root, &socket);
    tokio::spawn(rupd::drain::run_unwatched(root, socket));
    tokio::time::sleep(Duration::from_millis(300)).await;
    for seq in 1..=3 {
        let id = format!("a1:{seq}");
        let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
        let landed = Instant::now();
        rpc::spool::append(&queue, &id, &line.to_string()).unwrap();
        let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("the drain never woke")
            .unwrap();
        assert!(landed.elapsed() < Duration::from_secs(1));
        let mut lines = BufReader::new(stream).lines();
        let _identify = lines.next_line().await.unwrap().unwrap();
        let call: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(call["params"]["report"], id.as_str());
        let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
        lines
            .get_mut()
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a8473q_an_item_a_power_loss_emptied_is_removed_and_the_next_applies() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    let listener = UnixListener::bind(&socket).unwrap();
    let queue = rpc::spool::queue(&root, &socket);
    rpc::spool::append(&queue, "a1:1", "").unwrap();
    rpc::spool::append(
        &queue,
        "a1:2",
        r#"{"id":"a1:2","method":"agent.signal","params":{}}"#,
    )
    .unwrap();
    let drained = tokio::spawn(async move { rupd::drain::drain_once(&root, &socket).await });
    tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the empty item held its Agent's queue")
        .unwrap();
    drained.abort();
    assert!(!queue.join("a1:1").exists());
}
