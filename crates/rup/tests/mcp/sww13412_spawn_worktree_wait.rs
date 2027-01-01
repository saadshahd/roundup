use super::*;

fn spawn_daemon(socket: &Path, delay: Option<Duration>) {
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = if request["method"] == "agent.spawn" {
                        match delay {
                            Some(delay) => {
                                let _ =
                                    tokio::time::timeout(delay, std::future::pending::<()>()).await;
                            }
                            None => continue,
                        }
                        json!({ "id": "757" })
                    } else {
                        Value::Null
                    };
                    write_line(
                        &mut write,
                        &json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }),
                    )
                    .await;
                }
            });
        }
    });
}

async fn spawn_with(arguments: Value, delay: Option<Duration>) -> CallToolResult {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("slow.sock");
    spawn_daemon(&socket, delay);
    let shim = spawn_shim(&socket, "a1").await;
    shim.call("agent_spawn", arguments).await
}

fn worktree() -> Value {
    json!({ "name": "audit", "role": "job", "worktree": { "branch": "audit" } })
}

#[tokio::test]
async fn sww13412_a_worktree_spawn_slower_than_ten_seconds_returns_the_child() {
    let reply = spawn_with(worktree(), Some(Duration::from_secs(12))).await;
    let body = serde_json::to_string(&reply).unwrap();
    assert_eq!(reply.is_error, Some(false), "{body}");
    assert!(body.contains("757"), "{body}");
    assert!(!body.contains("-32004"), "{body}");
}

#[tokio::test]
async fn sww13412_a_spawn_without_a_worktree_still_times_out_at_ten_seconds() {
    let (plain, stuck) = tokio::join!(
        spawn_with(json!({ "name": "audit", "role": "job" }), None),
        spawn_with(worktree(), None),
    );
    let body = serde_json::to_string(&plain).unwrap();
    assert_eq!(plain.is_error, Some(true), "{body}");
    assert!(body.contains("within 10 s"), "{body}");
    let body = serde_json::to_string(&stuck).unwrap();
    assert_eq!(stuck.is_error, Some(true), "{body}");
    assert!(body.contains("within 30 s"), "{body}");
}
