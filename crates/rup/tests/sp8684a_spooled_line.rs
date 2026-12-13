#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::json;

#[test]
fn sp8684a_a_50mb_response_spools_under_64kb() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    let big = "x".repeat(50 << 20);
    let payload = json!({
        "hook_event_name": "PostToolUse", "tool_use_id": "t", "tool_name": "Read",
        "tool_response": {"file": {"content": big}},
    })
    .to_string();
    let mut rup = Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["signal", "a1"])
        .env("RUPQ_DIR", &root)
        .env("RUPD_SOCKET", &socket)
        .env("ROUNDUP_ATTEMPT", "1")
        .env_remove("ROUNDUP_MACHINE")
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    rup.stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    assert!(rup.wait().unwrap().success());

    let items = rpc::spool::pending(&rpc::spool::queue(&root, &socket)).unwrap();
    assert_eq!(items.len(), 1);
    let line = items[0].line().unwrap();
    assert!(line.len() < 64 * 1024, "the line is {} bytes", line.len());
}
