#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::Path;
use std::time::Duration;

use child_run::Run;
use serde_json::{Value, json};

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
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "seed"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ia8643c_hot_methods_stay_under_50_ms_with_ten_working_agents() {
    let run = Run::start_with(repository).await;
    run.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let mut agents = Vec::new();
    for n in 0..10 {
        let node = run
            .user
            .request(
                "agent.spawn",
                json!({"name": format!("a{n}"), "cwd": run.dir.path(), "prompt": null, "parent": null}),
            )
            .await
            .unwrap();
        agents.push((node["id"].clone(), node["attempt"].clone()));
    }

    let began = std::time::Instant::now();
    let mut pace = tokio::time::interval(Duration::from_secs(1));
    while began.elapsed() < Duration::from_secs(30) {
        pace.tick().await;
        let mut calls = Vec::new();
        for (id, attempt) in &agents {
            let user = run.user.clone();
            let (id, attempt) = (id.clone(), attempt.clone());
            calls.push(tokio::spawn(async move {
                user.request(
                    "agent.signal",
                    json!({"id": id, "attempt": attempt, "payload": {"hook_event_name": "Notification"}}),
                )
                .await
                .unwrap();
                user.request("agent.worktreeState", json!({"id": id}))
                    .await
                    .unwrap();
            }));
        }
        run.user.request("rail.tree", Value::Null).await.unwrap();
        for call in calls {
            call.await.unwrap();
        }
    }

    let rows: Vec<contracts::BusyRow> =
        serde_json::from_value(run.user.request("daemon.busy", Value::Null).await.unwrap())
            .unwrap();
    for name in ["agent.worktreeState", "rail.tree", "agent.signal"] {
        let row = rows.iter().find(|row| row.name == name).unwrap();
        let mean = row.wall_ms / row.calls as f64;
        assert!(
            mean < 50.0,
            "{name} averaged {mean:.1} ms over {} calls",
            row.calls
        );
    }
}
