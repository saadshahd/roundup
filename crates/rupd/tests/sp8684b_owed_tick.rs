//! SP8684b: a drain tick reads only what this Daemon owes. OC8711e: a file event names its Extension.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::alloc::System;
use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::json;
use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

/// The owner's moved Spool: 10,000 items of other Projects, 300 MB (sparse), none of them readable.
fn others(root: &std::path::Path) {
    for project in 0..100 {
        let queue = rpc::spool::queue(root, &std::path::PathBuf::from(format!("/p{project}.sock")));
        std::fs::create_dir_all(&queue).unwrap();
        for seq in 0..100 {
            let item = queue.join(format!("x{project}:{seq}"));
            std::fs::File::create(&item)
                .unwrap()
                .set_len(30_000)
                .unwrap();
            std::fs::set_permissions(&item, std::os::unix::fs::PermissionsExt::from_mode(0o000))
                .unwrap();
        }
    }
}

fn mine(root: &std::path::Path, socket: &std::path::Path) -> std::path::PathBuf {
    let queue = rpc::spool::queue(root, socket);
    for id in ["a1:1", "a1:2"] {
        let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
        rpc::spool::append(&queue, id, &line.to_string()).unwrap();
    }
    queue
}

fn daemon(socket: &std::path::Path) {
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let _call = lines.next_line().await.unwrap().unwrap();
                let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
                let _ = lines
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await;
            });
        }
    });
}

#[tokio::test(flavor = "current_thread")]
async fn sp8684b_a_tick_reads_none_of_another_projects_items() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    others(&root);
    let queue = mine(&root, &socket);
    daemon(&socket);

    // The pass lists only its own two items and applies both, whatever the other queues hold.
    let owed = rpc::spool::pending(&queue).unwrap();
    assert_eq!(owed.len(), 2);
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 2);
    assert!(rpc::spool::pending(&queue).unwrap().is_empty());
    // An empty own queue: a tick lists no item and starts no worker.
    let (mut workers, mut retry) = (HashMap::new(), rupd::drain::Backoff::default());
    rupd::drain::tick(&queue, &socket, &mut workers, &mut retry).await;
    assert!(workers.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn sp8684b_a_tick_allocates_under_1mb() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    others(&root);
    let queue = mine(&root, &socket);
    daemon(&socket);

    let (mut workers, mut retry) = (HashMap::new(), rupd::drain::Backoff::default());
    let region = Region::new(ALLOCATOR);
    rupd::drain::tick(&queue, &socket, &mut workers, &mut retry).await;
    for (_, worker) in workers.drain() {
        assert!(worker.await.unwrap().1);
    }
    let stats = region.change();
    assert!(
        stats.bytes_allocated < 1_000_000,
        "a tick allocated {} bytes",
        stats.bytes_allocated
    );
}

#[test]
fn oc8711e_an_event_rescans_only_its_extension() {
    let dir = PathBuf::from("/ext");
    let hit = rupd::touched(
        &dir,
        &[dir.join("echo/lib/a.js"), dir.join("echo/manifest.json")],
    );
    assert_eq!(hit.into_iter().collect::<Vec<_>>(), ["echo"]);
    assert!(rupd::touched(&dir, &[PathBuf::from("/elsewhere/x"), dir.clone()]).is_empty());
}

#[test]
fn oc8711e_an_idle_extensions_folder_allocates_under_1mb() {
    let dir = PathBuf::from("/ext");
    let paths: Vec<PathBuf> = (0..10).map(|n| dir.join(format!("x{n}/f"))).collect();
    let region = Region::new(ALLOCATOR);
    for _ in 0..1000 {
        std::hint::black_box(rupd::touched(&dir, &paths[..1]));
        std::hint::black_box(rupd::touched(&dir, &[PathBuf::from("/other")]));
    }
    assert!(region.change().bytes_allocated < 1_000_000);
}
