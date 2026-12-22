//! IH11660c, IH11660d: a bad item does not freeze the third start; one death sets nothing aside.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

fn queue(root: &Path) -> PathBuf {
    rpc::spool::queue(root, &root.with_file_name("rupd.sock"))
}

fn spool(root: &Path, id: &str) {
    let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
    rpc::spool::append(&queue(root), id, &line.to_string()).unwrap();
}

fn daemon(socket: &Path, never: &'static str) -> Arc<Mutex<Vec<String>>> {
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let log = Arc::clone(&log);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let call: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                let Some(report) = call["params"]["report"].as_str() else {
                    let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
                    let _ = lines
                        .get_mut()
                        .write_all(format!("{reply}\n").as_bytes())
                        .await;
                    return;
                };
                log.lock().push(report.to_owned());
                if report == never {
                    std::future::pending::<()>().await;
                }
                let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
                let _ = lines
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await;
            });
        }
    });
    seen
}

async fn died_in_hand(root: &Path, socket: &Path, never: &'static str) {
    let queue = queue(root);
    let seen = daemon(socket, never);
    let drain = tokio::spawn(rupd::drain::run(root.to_owned(), socket.to_owned()));
    tokio::time::timeout(Duration::from_secs(5), async {
        while !seen.lock().iter().any(|report| report == never) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(
        name_is_mark(&queue, never),
        "the item is in hand on disk while its handler runs"
    );
    drain.abort();
    let _ = drain.await;
}

fn name_is_mark(queue: &Path, id: &str) -> bool {
    std::fs::read_dir(queue).unwrap().any(|name| {
        let name = name.unwrap().file_name().to_string_lossy().into_owned();
        name.starts_with('.') && name.ends_with(id) && !name.starts_with("..")
    })
}

#[tokio::test]
async fn ih11660d_a_never_returning_item_is_set_aside_by_the_third_start() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, "a1:7");
    spool(&root, "b2:1");
    died_in_hand(&root, &socket, "a1:7").await;
    died_in_hand(&root, &socket, "a1:7").await;

    let seen = daemon(&socket, "a1:7");
    let drain = tokio::spawn(rupd::drain::run(root.clone(), socket.clone()));
    let aside = queue(&root).join(rpc::spool::SET_ASIDE).join("a1:7");
    tokio::time::timeout(Duration::from_secs(2), async {
        while !aside.is_file() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let mut stream = tokio::net::UnixStream::connect(&socket).await.unwrap();
    stream
        .write_all(
            b"{\"id\":1,\"method\":\"daemon.identify\"}\n{\"id\":2,\"method\":\"daemon.ping\"}\n",
        )
        .await
        .unwrap();
    let answer = tokio::time::timeout(
        Duration::from_secs(2),
        BufReader::new(stream).lines().next_line(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(answer.is_some());
    drain.abort();
    assert_eq!(seen.lock().iter().filter(|r| *r == "a1:7").count(), 0);
    assert!(aside.is_file());
}

#[tokio::test]
async fn ih11660c_one_death_applies_the_item_and_a_set_aside_file_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, "a1:7");
    died_in_hand(&root, &socket, "a1:7").await;

    let seen = daemon(&socket, "never");
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 1);
    assert_eq!(*seen.lock(), ["a1:7"]);
    assert!(rpc::spool::pending(&queue(&root)).unwrap().is_empty());

    let aside = queue(&root).join(rpc::spool::SET_ASIDE);
    std::fs::create_dir_all(&aside).unwrap();
    std::fs::write(aside.join("a1:9"), "kept bytes").unwrap();
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1);
    std::fs::File::open(queue(&root))
        .unwrap()
        .set_modified(old)
        .unwrap();
    let other = rpc::spool::queue(&root, Path::new("/other.sock"));
    std::fs::create_dir_all(other.join(rpc::spool::SET_ASIDE)).unwrap();
    std::fs::write(other.join(rpc::spool::SET_ASIDE).join("c3:1"), "kept too").unwrap();
    std::fs::write(other.join("c3:2"), "{}").unwrap();
    std::fs::File::open(&other)
        .unwrap()
        .set_modified(old)
        .unwrap();

    rpc::spool::expire(&root, &queue(&root), rpc::spool::EXPIRY).unwrap();
    assert_eq!(
        std::fs::read_to_string(other.join(rpc::spool::SET_ASIDE).join("c3:1")).unwrap(),
        "kept too"
    );
    assert!(!other.join("c3:2").exists());
    assert_eq!(
        rupd::drain::drain_once(&root, &socket).await,
        0,
        "a set-aside file is no owed item"
    );
    assert_eq!(
        std::fs::read_to_string(aside.join("a1:9")).unwrap(),
        "kept bytes"
    );
}
