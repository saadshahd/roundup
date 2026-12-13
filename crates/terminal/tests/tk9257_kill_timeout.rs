#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::time::Duration;

use contracts::terminal::SpawnParams;
use rpc::Bus;
use terminal::Terminals;

fn params(dir: &std::path::Path, script: &str) -> SpawnParams {
    SpawnParams {
        cwd: dir.to_string_lossy().into_owned(),
        command: Some(vec!["sh".into(), "-c".into(), script.into()]),
        env: BTreeMap::new(),
        unset: Vec::new(),
        cols: 80,
        rows: 24,
        machine: None,
    }
}

#[tokio::test]
async fn tk9257_kill_timeout_clears_stopping_mark() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = terminals
        .spawn(params(
            dir.path(),
            "trap '' HUP TERM; while :; do echo flood; done",
        ))
        .await
        .unwrap();
    let result = terminals
        .kill_within_for_test(&spawned.id, Duration::from_millis(1))
        .await;
    assert!(result.is_err());
    assert!(!terminals.is_stopping_for_test(&spawned.id));
    let _ = terminals.kill(&spawned.id).await;
}

#[tokio::test]
async fn tk9257_ended_program_kill_is_ok() {
    let dir = tempfile::tempdir().unwrap();
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let spawned = terminals
        .spawn(params(dir.path(), "sleep 30"))
        .await
        .unwrap();
    terminals.kill(&spawned.id).await.unwrap();
}
