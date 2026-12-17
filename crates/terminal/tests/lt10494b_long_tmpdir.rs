#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use contracts::terminal::SpawnParams;
use rpc::Bus;
use terminal::Terminals;

#[tokio::test]
async fn lt10494b_terminal_opens_under_a_long_tmpdir() {
    let dir = tempfile::tempdir().unwrap();
    if std::env::var_os("LT10494B_CHILD").is_none() {
        let long = dir.path().join("t".repeat(120));
        std::fs::create_dir(&long).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "lt10494b_terminal_opens_under_a_long_tmpdir"])
            .env("TMPDIR", &long)
            .env("LT10494B_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
    let opened = terminals
        .spawn(SpawnParams {
            cwd: dir.path().to_string_lossy().into_owned(),
            command: Some(vec!["cat".into()]),
            env: BTreeMap::new(),
            unset: Vec::new(),
            cols: 80,
            rows: 24,
            machine: None,
        })
        .await;
    assert!(opened.is_ok(), "{:?}", opened.err());
}
