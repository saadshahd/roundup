#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use rpc::Client;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn repository(dir: &Path) {
    let bundled = std::process::Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/sidecar/bundle.sh"))
        .arg(dir.join("unused-sidecar"))
        .arg("--local-node")
        .status()
        .unwrap();
    assert!(bundled.success());
    // The fake `claude` opens no Channel, so a spawn's first note waits out this deadline.
    std::fs::write(dir.join("channel-deadline-ms"), "2000").unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "seed"]);
    let real = String::from_utf8(
        std::process::Command::new("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let wrapper = bin.join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ -e \"{fail}\" ] && [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\nsleep 1\necho 'fatal: Git deadline exceeded' >&2\nexit 1\nfi\nexec {real} \"$@\"\n",
            fail = dir.join("fail-worktree-add").display(),
            real = real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn parent(run: &Run) -> (Client, String) {
    run.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door}}),
        )
        .await
        .unwrap();
    (caller, door)
}

async fn told(run: &Run, door: &str) -> Vec<String> {
    run.user
        .request("message.list", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["to"] == door)
        .filter_map(|m| m["body"].as_str())
        .filter(|body| body.starts_with("[digest]"))
        .map(str::to_owned)
        .collect()
}

async fn start_door(run: &Run, door: &str) {
    run.user
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
}

async fn spawn(caller: &Client, run: &Run, name: &str) -> Result<Value, rpc::RpcError> {
    caller
        .request(
            "agent.spawn",
            json!({"name":name,"cwd":run.dir.path(),"role":"job","prompt":"Do the thing.","order":{"kind":"work","ask":"Do the thing.","limits":[]}}),
        )
        .await
}

#[tokio::test]
async fn sw10496a_a_failed_worktree_spawn_pushes_no_working_digest() {
    let run = Run::start_with(repository).await;
    let (caller, door) = parent(&run).await;
    start_door(&run, &door).await;
    std::fs::write(run.dir.path().join("fail-worktree-add"), "").unwrap();

    let err = spawn(&caller, &run, "doomed").await.unwrap_err();

    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    let until = Instant::now() + Duration::from_secs(4);
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    while Instant::now() < until {
        ticks.tick().await;
        let digests = told(&run, &door).await;
        assert!(
            digests.iter().all(|body| !body.contains("doomed")),
            "{digests:?}"
        );
    }
}

#[tokio::test]
async fn sw10496a_a_successful_spawn_still_pushes_its_digest() {
    let run = Run::start_with(repository).await;
    let (caller, door) = parent(&run).await;

    spawn(&caller, &run, "fine").await.unwrap();

    start_door(&run, &door).await;
    let until = Instant::now() + child_run::BOUND;
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    loop {
        ticks.tick().await;
        if told(&run, &door)
            .await
            .iter()
            .any(|body| body.contains("fine"))
        {
            return;
        }
        assert!(
            Instant::now() < until,
            "no digest names the spawn: {:?}",
            told(&run, &door).await
        );
    }
}
