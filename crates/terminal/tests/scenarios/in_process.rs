use std::time::Duration;

use crate::common::{drain, open, sh, until_exit};
use rpc::code;
use terminal::Output;

const STALL: Duration = Duration::from_secs(5);

#[tokio::test]
async fn x8_a_late_subscriber_sees_output_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let spawned = terminals
        .spawn(sh(dir.path(), "read go; seq 1 300"))
        .await
        .unwrap();
    let mut output = terminals.subscribe_output(&spawned.id).unwrap();
    terminals.write(&spawned.id, b"\n").await.unwrap();
    let printed = drain(&mut output).await;
    let numbers: Vec<u32> = printed
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect();
    assert_eq!(numbers, (1..=300).collect::<Vec<_>>());
}

#[tokio::test]
async fn x8_resize_is_usable_without_a_socket() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut spawned = terminals
        .spawn(sh(dir.path(), "read line; stty size"))
        .await
        .unwrap();
    terminals.resize(&spawned.id, 100, 30).await.unwrap();
    terminals.write(&spawned.id, b"\n").await.unwrap();
    let (printed, _) = until_exit(&mut spawned).await;
    assert!(printed.contains("30 100"), "{printed}");
}

#[tokio::test]
async fn x8_subscribing_to_an_unknown_terminal_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let err = terminals.subscribe("999").unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn x8_subscribing_to_an_exited_terminal_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut spawned = terminals.spawn(sh(dir.path(), "true")).await.unwrap();
    until_exit(&mut spawned).await;
    let err = terminals.subscribe(&spawned.id).unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn x8_a_slow_subscriber_never_blocks_the_reader() {
    let dir = tempfile::tempdir().unwrap();
    let (terminals, _) = open(&dir);
    let mut slow = terminals
        .spawn(sh(dir.path(), "yes x | head -c 8500000"))
        .await
        .unwrap();
    let mut draining = terminals.subscribe_output(&slow.id).unwrap();
    loop {
        match tokio::time::timeout(STALL, draining.next()).await {
            Err(_) => panic!("the reader was blocked: no output for {STALL:?}"),
            Ok(None) => break,
            Ok(Some(_)) => {}
        }
    }
    assert!(terminals.list().await.iter().all(|t| !t.running));
    assert!(matches!(slow.output.next().await, Some(Output::Gap { .. })));
    let (_, code) = until_exit(&mut slow).await;
    assert_eq!(code, Some(0));
}

#[tokio::test]
async fn u174_a_write_reaches_the_pty_within_a_frame() {
    const FRAME: Duration = Duration::from_millis(16);
    const START: &[u8] = b"\x1b[200~";
    const END: &[u8] = b"\x1b[201~";
    for bracketed in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (terminals, _) = open(&dir);
        let spawned = terminals.spawn(sh(dir.path(), "cat")).await.unwrap();
        let mut events = terminals.subscribe_output(&spawned.id).unwrap();
        let mut waits = Vec::new();
        for i in 0..100 {
            let needle = format!("file{i}.png");
            let mut bytes = Vec::new();
            if bracketed {
                bytes.extend_from_slice(START);
            }
            bytes.extend_from_slice(format!("'/p/it'\\''s a {needle}' ").as_bytes());
            if bracketed {
                bytes.extend_from_slice(END);
            }
            bytes.push(b'\n');
            let sent = std::time::Instant::now();
            terminals.write(&spawned.id, &bytes).await.unwrap();
            crate::common::until_printed(&mut events, &needle).await;
            waits.push(sent.elapsed());
        }
        waits.sort();
        let p95 = waits[94];
        assert!(
            p95 <= FRAME,
            "p95 {p95:?} over a frame (bracketed {bracketed})"
        );
        terminals.kill(&spawned.id).await.unwrap();
    }
}
