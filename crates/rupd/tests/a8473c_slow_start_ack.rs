#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use serde_json::json;

const BOUND: Duration = Duration::from_secs(20);
const HELD: Duration = Duration::from_millis(1500);

const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time, tty
if sys.argv[1:3] == ['plugin', 'list']:
    print('[]'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
tty.setraw(0)
resumed = '--resume' in sys.argv
if resumed:
    open('@DIR@' + '/launched', 'w').close()
    while not os.path.exists('@DIR@' + '/held'):
        time.sleep(0.02)
settings = json.load(open(sys.argv[sys.argv.index('--settings')+1]))
saved = os.path.join('@DIR@', 'config', 'projects', '-fixture')
os.makedirs(saved, exist_ok=True)
open(os.path.join(saved, '11111111-1111-4111-8111-111111111111.jsonl'), 'w').close()
payload = json.dumps({'hook_event_name':'SessionStart','source':'resume' if resumed else 'startup','session_id':'11111111-1111-4111-8111-111111111111'})
for group in settings['hooks']['SessionStart']:
    for hook in group['hooks']:
        subprocess.run(hook['command'], shell=True, input=payload, text=True, check=True, stdout=subprocess.DEVNULL)
print('RESUMED' if resumed else 'SAVED', flush=True)
while True:
    data = os.read(0, 1)
    if not data or data == b'\x03': break
"#;

async fn until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    let mut ticks = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(BOUND, async {
        loop {
            ticks.tick().await;
            if done().await {
                return;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never saw {what}"));
}

#[tokio::test]
async fn a8473c_a_slow_daemon_still_acks_the_start_signal() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let fake = dir.path().join("claude");
    std::fs::write(&fake, FAKE.replace("@DIR@", dir.path().to_str().unwrap())).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        dir.path(),
        true,
        |command| {
            command
                .env("ROUNDUP_DATA_DIR", data.path())
                .env("ROUNDUP_CLAUDE_BIN", &fake)
                .env("ROUNDUP_RUP_BIN", rup)
                .env("CLAUDE_CONFIG_DIR", dir.path().join("config"))
                .stderr(std::process::Stdio::null());
        },
    );
    let user = rpc::Client::connect(&daemon.socket).await.unwrap();
    let node = user
        .request("agent.spawn", json!({"name":"child","cwd":dir.path()}))
        .await
        .unwrap();
    until("the first run's hook", async || {
        let screen = user
            .request("terminal.read", json!({"id":node["terminal_id"],"after":0}))
            .await
            .unwrap();
        screen["text"].as_str().unwrap().contains("SAVED")
    })
    .await;
    rupd_harness::spool_drained(dir.path()).await;
    user.request("agent.stop", json!({"id":node["id"]}))
        .await
        .unwrap();

    let resume = user.request("agent.resume", json!({"id":node["id"]}));
    let slow = async {
        until("the resumed run launch", async || {
            dir.path().join("launched").is_file()
        })
        .await;
        let folder = rupd::data::project_data(data.path(), dir.path()).unwrap();
        let db = rusqlite::Connection::open(folder.join("project.db")).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        std::fs::write(dir.path().join("held"), "").unwrap();
        let held = std::time::Instant::now();
        until("the signal in the Spool", async || {
            !rpc::spool::pending(&rpc::spool::queue(
                &dir.path().join("rupq"),
                &dir.path().join("rupd.sock"),
            ))
            .unwrap()
            .is_empty()
        })
        .await;
        tokio::time::sleep(HELD.saturating_sub(held.elapsed())).await;
        db.execute_batch("ROLLBACK").unwrap();
    };
    let (resumed, ()) = tokio::join!(resume, slow);
    let resumed = resumed.unwrap_or_else(|error| panic!("the resume failed: {error:?}"));
    assert_eq!(resumed["id"], node["id"]);

    rupd_harness::spool_drained(dir.path()).await;
    let tree = user.request("rail.tree", ()).await.unwrap();
    let after = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == node["id"])
        .unwrap();
    assert_eq!(after["attempt"], "2", "one start ack: one new Attempt");
}
