use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn signal(dir: &std::path::Path) -> Child {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["signal", "1"])
        .env("RUPD_SOCKET", dir.join("rupd.sock"))
        .env("RUPQ_DIR", dir.join("rupq"))
        .env("ROUNDUP_ATTEMPT", "1")
        .env_remove("ROUNDUP_MACHINE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"hook_event_name":"Stop"}"#)
        .unwrap();
    child
}

#[test]
fn a8473o_a_burst_of_100_signals_leaves_every_seq_in_the_spool_or_a_trace() {
    let dir = tempfile::tempdir().unwrap();
    let queue = rpc::spool::queue(&dir.path().join("rupq"), &dir.path().join("rupd.sock"));
    let mut children = Vec::new();
    for _ in 0..100 {
        children.push((Instant::now(), signal(dir.path())));
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut traced = 0;
    for (started, child) in children {
        let output = child.wait_with_output().unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        if !output.status.success() {
            assert!(!output.stderr.is_empty());
            traced += 1;
        }
    }
    let written: Vec<String> = rpc::spool::pending(&queue)
        .unwrap()
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    assert_eq!(written.len() + traced, 100, "{written:?}");
    assert_eq!(traced, 0, "{traced} reports were traced as lost");
    for seq in 1..=100 {
        assert!(written.contains(&format!("1:{seq}")), "seq {seq} missing");
    }
}

#[test]
fn a8473o_a_signal_that_times_out_on_the_lock_leaves_a_trace() {
    let dir = tempfile::tempdir().unwrap();
    let queue = rpc::spool::queue(&dir.path().join("rupq"), &dir.path().join("rupd.sock"));
    let held = rpc::spool::locked(&queue).unwrap();
    let started = Instant::now();
    let output = signal(dir.path()).wait_with_output().unwrap();
    drop(held);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("the Spool is locked"));
    assert!(rpc::spool::pending(&queue).unwrap().is_empty());
}
