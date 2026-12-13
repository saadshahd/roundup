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
use std::time::Duration;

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

fn repository_failing_deletes(times: u32) -> impl FnOnce(&Path) {
    move |dir| {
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
        let marker = dir.join("delete-fails");
        std::fs::write(&marker, times.to_string()).unwrap();
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let wrapper = dir.join("bin/git");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\n\
                 if [ \"$1 $2\" = \"worktree remove\" ]; then\n\
                 n=$(cat '{m}')\n\
                 if [ \"$n\" -gt 0 ]; then echo $((n-1)) > '{m}'; echo 'fake: cannot delete' >&2; exit 1; fi\n\
                 fi\n\
                 exec {real} \"$@\"\n",
                m = marker.display(),
                real = real.trim()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

async fn agent(run: &Run) -> Value {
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
        .unwrap();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    caller
        .request(
            "agent.spawn",
            json!({"name":"builder","cwd":run.dir.path(),"role":"job"}),
        )
        .await
        .unwrap()
}

async fn on_rail(run: &Run, id: &str) -> bool {
    run.user
        .request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["id"] == json!(id))
}

async fn remove(run: &Run, id: &str, operation: &str) {
    run.user
        .request(
            "rail.removeSelection",
            json!({"ids":[id],"operation":operation,"worktree":"discard"}),
        )
        .await
        .unwrap();
}

async fn failure(
    events: &mut Client,
    operation: &str,
    within: Duration,
) -> Option<Vec<contracts::RemovalCause>> {
    tokio::time::timeout(within, async {
        while let Some(event) = events.next_event().await {
            if let contracts::EventData::RailRemovalFailed {
                operation: op,
                causes,
                ..
            } = event.data
                && op == operation
            {
                return Some(causes);
            }
        }
        None
    })
    .await
    .unwrap_or(None)
}

async fn until_off_rail(run: &Run, events: &mut Client, id: &str, folder: &Path) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while on_rail(run, id).await || folder.exists() {
            let _ = tokio::time::timeout(Duration::from_millis(50), events.next_event()).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{id} stays"));
}

async fn subscribed(run: &Run) -> Client {
    let events = Client::connect(&run.daemon.socket).await.unwrap();
    events.request("events.subscribe", json!({})).await.unwrap();
    events
}

#[tokio::test]
async fn rc9601a_a_removal_that_failed_once_succeeds_on_retry() {
    let run = Run::start_with(repository_failing_deletes(1)).await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    std::fs::write(folder.join("fresh.txt"), "untracked").unwrap();
    std::fs::write(folder.join(".gitignore"), "target\n").unwrap();
    std::fs::create_dir_all(folder.join("target")).unwrap();
    std::fs::write(folder.join("target/out"), "ignored").unwrap();
    let mut events = subscribed(&run).await;

    remove(&run, id, "rc9601a-1").await;
    assert!(
        failure(&mut events, "rc9601a-1", Duration::from_secs(10))
            .await
            .is_some()
    );
    assert!(on_rail(&run, id).await);

    remove(&run, id, "rc9601a-2").await;
    until_off_rail(&run, &mut events, id, &folder).await;
    assert_eq!(
        failure(&mut events, "rc9601a-2", Duration::from_millis(500)).await,
        None
    );
}

#[tokio::test]
async fn rc9601b_a_second_failure_sends_its_step_and_cause_again() {
    let run = Run::start_with(repository_failing_deletes(2)).await;
    let node = agent(&run).await;
    let id = node["id"].as_str().unwrap();
    let mut events = subscribed(&run).await;

    for operation in ["rc9601b-1", "rc9601b-2"] {
        remove(&run, id, operation).await;
        let causes = failure(&mut events, operation, Duration::from_secs(10))
            .await
            .unwrap();
        assert_eq!(causes.len(), 1);
        assert_eq!(causes[0].id, id);
        assert_eq!(causes[0].step, contracts::RemovalStep::Delete);
        assert!(
            causes[0].message.contains("fake: cannot delete"),
            "{causes:?}"
        );
        assert!(on_rail(&run, id).await);
    }

    let log = std::fs::read_to_string(run.data.path().join("rupd.log")).unwrap();
    let lines: Vec<_> = log
        .lines()
        .filter(|l| l.contains("failed at Delete") && l.contains("fake: cannot delete"))
        .collect();
    assert_eq!(lines.len(), 2, "{log}");
    assert!(lines[0].contains("rc9601b-1") && lines[1].contains("rc9601b-2"));
}
