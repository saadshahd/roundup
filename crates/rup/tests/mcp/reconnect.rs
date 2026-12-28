use super::*;

fn answering_daemon(socket: &Path) -> tokio::task::JoinHandle<()> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": [] });
                    write_line(&mut write, &reply).await;
                }
            });
        }
    })
}

#[tokio::test]
async fn m3a_a_daemon_away_at_the_start_costs_no_tool_for_life() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let shim = spawn_shim(&socket, "a1").await;
    let offered = shim.client.list_all_tools().await.unwrap();
    assert!(offered.iter().any(|tool| tool.name == "message_send"));
    let away = shim.call("todo_list", json!({})).await;
    assert!(error_text(&away).contains("not sent"));

    let mut requests = fake_daemon(
        &socket,
        &[
            "daemon.identify",
            "agent.channelUp",
            "rail.tree",
            "todo.list",
        ],
    );

    loop {
        let request = tokio::time::timeout(BOUND, requests.recv()).await;
        if request.unwrap().unwrap()["method"] == "agent.channelUp" {
            break;
        }
    }
    let reached = shim.call("todo_list", json!({})).await;
    assert_eq!(reached.is_error, Some(false));
}

#[tokio::test]
async fn m3a_a_channel_report_cut_off_by_a_dying_daemon_is_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (reported, mut reports) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut cut_off = false;
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let request: Value = serde_json::from_str(&line).unwrap();
                if request["method"] == "agent.channelUp" {
                    let _ = reported.send(());
                    if !std::mem::replace(&mut cut_off, true) {
                        break;
                    }
                }
                let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": [] });
                write_line(&mut write, &reply).await;
            }
        }
    });

    let shim = spawn_shim(&socket, "a1").await;
    shim.client.list_all_tools().await.unwrap();
    for _ in 0..2 {
        tokio::time::timeout(BOUND, reports.recv())
            .await
            .expect("the Channel report arrived")
            .unwrap();
    }
}

#[tokio::test]
async fn m5179_a_closed_daemon_fails_the_call_and_the_shim_stays_up() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let mut shim = spawn_shim(&socket, "a1").await;
    assert_eq!(
        shim.call("todo_list", json!({})).await.is_error,
        Some(false)
    );
    daemon.abort();
    let _ = daemon.await;

    let result = shim.call("todo_list", json!({})).await;

    assert_eq!(result.is_error, Some(true));
    let message = error_text(&result);
    assert!(
        message.contains("todo_list") && message.contains("not sent"),
        "{message}"
    );
    assert!(shim.child.try_wait().unwrap().is_none());
}

#[tokio::test]
async fn m5179_the_next_call_reaches_the_reopened_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;
    assert_eq!(shim.call("todo_list", json!({})).await.is_error, Some(true));

    let _reopened = answering_daemon(&socket);

    assert_eq!(
        shim.call("todo_list", json!({})).await.is_error,
        Some(false)
    );
}

#[tokio::test]
async fn m5179_no_error_asks_for_an_mcp_reconnect() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;

    let message = error_text(&shim.call("todo_list", json!({})).await);

    assert!(
        !message.contains("/mcp") && !message.contains("Restart roundup"),
        "{message}"
    );
}

fn dropping_daemon(socket: &Path) {
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    if request["method"] == "todo.list" {
                        return;
                    }
                    let reply = json!({ "jsonrpc": "2.0", "id": request["id"], "result": null });
                    write_line(&mut write, &reply).await;
                }
            });
        }
    });
}

#[tokio::test]
async fn m5179_a_request_lost_after_sending_may_have_been_applied() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    dropping_daemon(&socket);
    let mut shim = spawn_shim(&socket, "a1").await;

    let result = shim.call("todo_list", json!({})).await;

    let message = error_text(&result);
    assert!(
        message.contains("todo_list") && message.contains("may have been applied"),
        "{message}"
    );
    assert!(shim.child.try_wait().unwrap().is_none());
}

#[tokio::test]
async fn rs9995c_the_tool_error_tells_a_missing_socket_from_a_dead_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;

    let dead = error_text(&shim.call("todo_list", json!({})).await);
    assert!(
        dead.contains(&format!("no Daemon at {}", socket.display())),
        "{dead}"
    );
    assert!(dead.contains("\nDaemon not answering"), "{dead}");

    std::fs::remove_file(&socket).unwrap();
    let missing = error_text(&shim.call("todo_list", json!({})).await);
    assert!(
        missing.contains(&format!("no Daemon at {}", socket.display())),
        "{missing}"
    );
    assert!(missing.contains("\nsocket file missing"), "{missing}");

    let _reopened = answering_daemon(&socket);
    assert_eq!(
        shim.call("todo_list", json!({})).await.is_error,
        Some(false)
    );
}

#[tokio::test]
async fn rs9995b_the_next_tool_call_reaches_the_rebound_daemon() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;
    assert_eq!(
        shim.call("todo_list", json!({})).await.is_error,
        Some(false)
    );
    std::fs::remove_file(&project.socket).unwrap();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    loop {
        tick.tick().await;
        if shim.call("todo_list", json!({})).await.is_error == Some(false) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the socket was never rebound"
        );
    }
    assert!(project.socket.exists());
}

#[tokio::test]
async fn m11683_a_daemon_back_within_the_wait_answers_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;
    let again = socket.clone();
    let revived = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        Some(answering_daemon(&again))
    });

    let result = shim.call("todo_list", json!({})).await;

    assert_eq!(result.is_error, Some(false));
    assert!(!socket.with_file_name("pending-calls.json").exists());
    let _daemon = revived.await.unwrap();
}

#[tokio::test]
async fn m12953_a_daemon_gone_past_the_restart_wait_is_held_once() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;

    let started = tokio::time::Instant::now();
    let result = shim.call("todo_list", json!({})).await;

    assert_eq!(result.is_error, Some(true));
    assert!(error_text(&result).contains("not sent"));
    assert!(started.elapsed() >= Duration::from_secs(45));
    assert!(started.elapsed() < Duration::from_secs(75));
    let bytes = std::fs::read(socket.with_file_name("pending-calls.json")).unwrap();
    let calls: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(calls.len(), 1);
}

#[tokio::test]
async fn m12953_a_daemon_back_after_thirty_seconds_answers_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let daemon = answering_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;
    daemon.abort();
    let _ = daemon.await;
    let again = socket.clone();
    let revived = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        (answering_daemon(&again),)
    });

    let result = shim.call("todo_list", json!({})).await;

    assert_eq!(result.is_error, Some(false));
    assert!(!socket.with_file_name("pending-calls.json").exists());
    let (_daemon,) = revived.await.unwrap();
}

#[tokio::test]
async fn m12881_the_start_and_the_tool_list_keep_the_short_wait() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let started = tokio::time::Instant::now();
    let shim = spawn_shim(&socket, "a1").await;
    shim.client.list_all_tools().await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn m11683_a_request_lost_after_sending_is_not_resent() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    dropping_daemon(&socket);
    let shim = spawn_shim(&socket, "a1").await;

    let started = tokio::time::Instant::now();
    let result = shim.call("todo_list", json!({})).await;

    assert!(error_text(&result).contains("may have been applied"));
    assert!(started.elapsed() < Duration::from_secs(3));
}
