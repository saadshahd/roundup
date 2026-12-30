#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use contracts::terminal::{CatchUp, CatchUpParams, ReadParams};
use rpc::{Bus, code};
use terminal::Terminals;

fn open() -> (tempfile::TempDir, Terminals, String) {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let id = terminals.open_read_only("7", 80, 24).unwrap();
    (dir, terminals, id)
}

#[tokio::test]
async fn hu17_a_ci_terminal_refuses_writes() {
    let (_dir, terminals, id) = open();
    let write = terminals.write(&id, b"x").await.unwrap_err();
    assert_eq!(write.code, code::CONFLICT);
    assert!(write.message.contains("read-only"), "{}", write.message);
    let resize = terminals.resize(&id, 100, 30).await.unwrap_err();
    assert_eq!(resize.code, code::CONFLICT);
    assert!(resize.message.contains("read-only"), "{}", resize.message);
}

#[tokio::test]
async fn hu17_the_bytes_reach_the_terminal_unparsed() {
    let (_dir, terminals, id) = open();
    let chunks: [&[u8]; 3] = [b"one\r\n", b"\x1b[2J\x1b[Htwo", b" three\x1b[31m"];
    for chunk in chunks {
        terminals.append(&id, chunk).unwrap();
    }
    let read = terminals
        .read(&ReadParams {
            id: id.clone(),
            after: Some(0),
            reader: None,
            max: None,
        })
        .unwrap();
    assert!(read.text.contains("two three"), "{}", read.text);
    let info = terminals.list().await.remove(0);
    let CatchUp::Contiguous { data, .. } = terminals
        .catch_up(&CatchUpParams {
            id,
            incarnation: info.incarnation,
            after: 0,
        })
        .unwrap()
    else {
        panic!("a gap")
    };
    assert_eq!(
        STANDARD.decode(data).unwrap(),
        chunks.concat(),
        "the log holds the bytes as they came"
    );
}

#[tokio::test]
async fn af28_a_read_only_terminal_id_is_not_reused_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let id = terminals.open_read_only("7", 80, 24).unwrap();
    drop(terminals);
    let restarted = Terminals::open(dir.path(), Bus::new()).unwrap();
    assert!(restarted.was_removed(&id));
    let next = restarted.open_read_only("7", 80, 24).unwrap();
    assert_ne!(next, id);
}
