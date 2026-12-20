#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::disallowed_methods
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use contracts::EventData;
use contracts::agent::EndedBy;
use rpc::Client;
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(20);
const NEW_DAEMON: Duration = Duration::from_secs(10);
const STALL: Duration = Duration::from_secs(30);

const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time, tty
if sys.argv[1:3] == ['plugin', 'list']:
    print('[]'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
here = '@DIR@'
open(here + '/pid', 'w').write(str(os.getpid()))
tty.setraw(0)
settings = json.load(open(sys.argv[sys.argv.index('--settings') + 1]))
def hook(event, fields):
    fields['hook_event_name'] = event
    for group in settings['hooks'][event]:
        for item in group['hooks']:
            subprocess.run(item['command'], shell=True, input=json.dumps(fields), text=True, check=True, stdout=subprocess.DEVNULL)
hook('SessionStart', {'session_id': '11111111-1111-4111-8111-111111111111', 'source': 'startup'})
hook('UserPromptSubmit', {'prompt': 'work'})
print('TURN', flush=True)
while not os.path.exists(here + '/finish'):
    if os.path.exists(here + '/tool'):
        os.unlink(here + '/tool')
        hook('PreToolUse', {'tool_name': 'Read'})
        open(here + '/toolled', 'w').close()
    time.sleep(0.02)
hook('Stop', {})
print('DONE', flush=True)
while True:
    data = os.read(0, 1)
    if not data or data == b'\x03': break
"#;

#[derive(Clone, Copy, Debug)]
enum Kill {
    Signal9,
    Stalled,
    AppQuits,
    BundleReplaced,
}

fn launch(dir: &Path, data: &Path) -> rupd_harness::Rupd {
    rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        dir,
        true,
        |command| {
            command
                .env("TMPDIR", dir.join("core-tmp"))
                .env("ROUNDUP_DATA_DIR", data)
                .env("ROUNDUP_CLAUDE_BIN", dir.join("claude"))
                .env("ROUNDUP_RUP_BIN", dir.join("bin/rup"))
                .env("ROUNDUP_SIDECAR_DIR", dir.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", dir.join("config"))
                .stderr(std::process::Stdio::null());
        },
    )
}

async fn until<T>(what: &str, mut probe: impl AsyncFnMut() -> Option<T>) -> T {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(BOUND, async {
        loop {
            tick.tick().await;
            if let Some(found) = probe().await {
                return found;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never saw {what}"))
}

fn signal(name: &str, pid: u32) {
    let status = Command::new("kill")
        .args([name, &pid.to_string()])
        .status()
        .unwrap();
    assert!(status.success(), "kill {name} {pid}");
}

fn alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

async fn node(user: &Client, id: &str) -> Value {
    let tree = user.request("rail.tree", ()).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap()
        .clone()
}

fn written(dir: &Path, agent: &str) -> u64 {
    std::fs::read_to_string(dir.join("rupq/seq").join(agent))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn mark(data: &Path, dir: &Path, agent: &str) -> u64 {
    let folder = rupd::data::project_data(data, dir).unwrap();
    let db = rusqlite::Connection::open(folder.join("project.db")).unwrap();
    db.query_row(
        "SELECT seq FROM report_marks WHERE agent = ?1",
        [agent],
        |row| row.get::<_, i64>(0).map(i64::cast_unsigned),
    )
    .unwrap()
}

async fn survives(kill: Kill) {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let path = dir.path();
    std::fs::create_dir_all(path.join("core-tmp")).unwrap();
    std::fs::write(path.join("core-tmp/herdr-core-persist"), "").unwrap();
    std::fs::create_dir_all(path.join("bin")).unwrap();
    let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    std::fs::copy(&rup, path.join("bin/rup")).unwrap();
    let fake = path.join("claude");
    std::fs::write(&fake, FAKE.replace("@DIR@", path.to_str().unwrap())).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();

    let mut first = launch(path, data.path());
    let user = Client::connect(&first.socket).await.unwrap();
    let spawned = user
        .request("agent.spawn", json!({"name":"child","cwd":path}))
        .await
        .unwrap();
    let id = spawned["id"].as_str().unwrap().to_owned();
    until("the turn", async || {
        let screen = user
            .request(
                "terminal.read",
                json!({"id":spawned["terminal_id"],"after":0}),
            )
            .await
            .unwrap();
        screen["text"]
            .as_str()
            .unwrap()
            .contains("TURN")
            .then_some(())
    })
    .await;
    rupd_harness::agent_spool_drained(path, &id).await;
    let before = node(&user, &id).await;
    assert_eq!(before["status"]["kind"], "working", "{before}");
    let pid: u32 = std::fs::read_to_string(path.join("pid"))
        .unwrap()
        .parse()
        .unwrap();
    drop(user);

    let daemon_pid = first.child.id();
    first.leave_survivors();
    if matches!(kill, Kill::Stalled) {
        signal("-STOP", daemon_pid);
    }
    std::fs::write(path.join("tool"), "").unwrap();
    until("a hook in the gap", async || {
        path.join("toolled").exists().then_some(())
    })
    .await;
    match kill {
        Kill::Signal9 => signal("-KILL", daemon_pid),
        Kill::Stalled => {
            tokio::time::sleep(STALL).await;
            signal("-KILL", daemon_pid);
        }
        Kill::AppQuits => signal("-TERM", daemon_pid),
        Kill::BundleReplaced => {
            std::fs::copy(&rup, path.join("bin/rup.new")).unwrap();
            std::fs::rename(path.join("bin/rup.new"), path.join("bin/rup")).unwrap();
            signal("-KILL", daemon_pid);
        }
    }
    drop(first);
    let _ = std::fs::remove_file(path.join("rupd.sock"));

    let started = Instant::now();
    let second = launch(path, data.path());
    let user = Client::connect(&second.socket).await.unwrap();
    let mut watcher = Client::connect(&second.socket).await.unwrap();
    watcher
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    let after = until("the run reattached", async || {
        let after = node(&user, &id).await;
        (!after["terminal_id"].is_null()).then_some(after)
    })
    .await;
    assert!(started.elapsed() < NEW_DAEMON, "{:?}", started.elapsed());
    assert!(alive(pid), "{kill:?}: the same claude pid is alive");
    assert_eq!(after["attempt"], before["attempt"], "{kill:?}");
    assert_eq!(after["status"], before["status"], "{kill:?}");
    assert!(
        !after["status"].to_string().contains("Did not start"),
        "{kill:?}: {after}"
    );

    std::fs::write(path.join("finish"), "").unwrap();
    rupd_harness::agent_spool_drained(path, &id).await;
    until("the Stop applied", async || {
        (node(&user, &id).await["status"]["kind"] == "idle").then_some(())
    })
    .await;
    until("the Mark reached the last report", async || {
        (mark(data.path(), path, &id) == written(path, &id)).then_some(())
    })
    .await;

    user.request("agent.stop", json!({"id": id})).await.unwrap();
    let end = tokio::time::timeout(BOUND, async {
        loop {
            if let EventData::AgentStatus(status) = watcher.next_event().await.unwrap().data
                && status.id == id
                && let Some(end) = status.end
            {
                return end;
            }
        }
    })
    .await
    .expect("the stop's end record");
    assert_eq!(end.ended_by, EndedBy::UserStop, "{kill:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a8473f_a_run_survives_each_kill_point() {
    tokio::join!(
        survives(Kill::Signal9),
        survives(Kill::Stalled),
        survives(Kill::AppQuits),
        survives(Kill::BundleReplaced),
    );
}
