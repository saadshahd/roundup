use std::future::Future;
use std::sync::Arc;

use crate::common::{PATIENCE, open, sh, until_printed};
use rpc::{Bus, code};
use terminal::Terminals;

const STUCK: &str = "stty raw -echo; echo ready; exec sleep 60";
const CHUNK: usize = 1 << 16;

fn small_pool<F: Future>(test: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread()
        .max_blocking_threads(1)
        .enable_all()
        .build()
        .unwrap()
        .block_on(test)
}

#[test]
fn x9_kill_returns_while_writes_are_stuck() {
    small_pool(async {
        let dir = tempfile::tempdir().unwrap();
        let (terminals, _) = open(&dir);
        let mut spawned = terminals.spawn(sh(dir.path(), STUCK)).await.unwrap();
        until_printed(&mut spawned.output, "ready").await;
        tokio::time::timeout(PATIENCE, async {
            for _ in 0..4 {
                terminals.write(&spawned.id, &[0; CHUNK]).await.unwrap();
            }
            terminals.kill(&spawned.id).await.unwrap();
        })
        .await
        .expect("kill is not parked up by writes");
    });
}

#[test]
fn x9_a_write_that_cannot_be_queued_is_conflict() {
    small_pool(async {
        let dir = tempfile::tempdir().unwrap();
        let (terminals, _) = open(&dir);
        let mut spawned = terminals.spawn(sh(dir.path(), STUCK)).await.unwrap();
        until_printed(&mut spawned.output, "ready").await;
        let refused = tokio::time::timeout(PATIENCE, async {
            loop {
                if let Err(err) = terminals.write(&spawned.id, &[0; CHUNK]).await {
                    return err;
                }
            }
        })
        .await
        .expect("a full queue refuses instead of waiting");
        assert_eq!(refused.code, code::CONFLICT);
        terminals.kill(&spawned.id).await.unwrap();
    });
}

#[tokio::test]
async fn x9_a_killed_program_is_gone_and_a_second_kill_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let (release, held) = tokio::sync::mpsc::unbounded_channel::<()>();
    let held = Arc::new(tokio::sync::Mutex::new(held));
    let terminals = Terminals::open(dir.path(), Bus::new())
        .unwrap()
        .with_exit_hold(move || {
            let held = Arc::clone(&held);
            async move {
                let _ = held.lock().await.recv().await;
            }
        });
    let mut spawned = terminals
        .spawn(sh(dir.path(), "trap '' HUP; echo ready; exec cat"))
        .await
        .unwrap();
    until_printed(&mut spawned.output, "ready").await;
    terminals.kill(&spawned.id).await.unwrap();
    let again = terminals.kill(&spawned.id).await;
    release.send(()).unwrap();
    assert_eq!(again.unwrap_err().code, code::NOT_FOUND);
}
