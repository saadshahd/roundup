use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn daemon_listing(socket: &Path, reads: Vec<Value>) {
    let listener = UnixListener::bind(socket).unwrap();
    let reads = Arc::new(reads);
    let seen = Arc::new(AtomicUsize::new(0));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (reads, seen) = (Arc::clone(&reads), Arc::clone(&seen));
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = match request["method"].as_str().unwrap() {
                        "agent.spawn" => {
                            seen.store(1, Ordering::SeqCst);
                            continue;
                        }
                        "rail.tree" => {
                            reads[seen.load(Ordering::SeqCst).min(reads.len() - 1)].clone()
                        }
                        _ => Value::Null,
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

fn child(id: &str, name: &str) -> Value {
    json!({ "kind": "group", "id": id, "name": name, "parent": "a1", "order": 0 })
}

async fn spawn_named(shim: &Shim, name: &str) -> String {
    let timed_out = shim
        .call("agent_spawn", json!({ "name": name, "role": "job" }))
        .await;
    error_text(&timed_out)
}

#[tokio::test]
async fn sa11346a_a_timed_out_spawn_names_the_child_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    daemon_listing(
        &socket,
        vec![
            json!([]),
            json!([child("757", "audit"), child("700", "other")]),
        ],
    );
    let shim = spawn_shim(&socket, "a1").await;

    let message = spawn_named(&shim, "audit").await;

    assert!(message.contains("started: 757"), "{message}");
    assert!(message.contains("a retry is not needed"), "{message}");
    assert!(!message.contains("700"), "{message}");
    assert!(
        message.contains("-32004") || message.contains("got no answer"),
        "{message}"
    );
}

#[tokio::test]
async fn sa11346a_a_timeout_before_the_row_exists_names_no_child() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    daemon_listing(&socket, vec![json!([])]);
    let shim = spawn_shim(&socket, "a1").await;

    let message = spawn_named(&shim, "audit").await;

    assert!(
        message.contains("the call may have been applied"),
        "{message}"
    );
    assert!(!message.contains("started:"), "{message}");
}
