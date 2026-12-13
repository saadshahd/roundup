use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agents::worktree::Git;
use contracts::EventData;
use serde_json::{Value, json};

use crate::common::Fixture;

fn counting_git(bin: &Path, log: &Path) -> Git {
    let path = std::env::var("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|candidate| candidate.is_file())
        .unwrap();
    let script = bin.join("git");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\nexec '{}' \"$@\"\n",
            log.display(),
            real.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    Git::with_path(format!("{}:{path}", bin.display()))
}

fn calls(log: &Path) -> usize {
    std::fs::read_to_string(log).map_or(0, |text| text.lines().count())
}

async fn on(f: &Fixture) -> (String, PathBuf) {
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let node = f.spawn(None, None).await.unwrap();
    let path = node.worktree().expect("a Worktree").path.into();
    (node.base.id, path)
}

async fn settled() {
    tokio::time::sleep(Duration::from_secs(2)).await;
}

async fn state(f: &Fixture, id: &str) -> Value {
    f.call("agent.worktreeState", json!({"id": id}))
        .await
        .unwrap()
}

async fn state_events(rx: &mut rpc::Live, id: &str, window: Duration) -> Vec<Value> {
    let mut seen = Vec::new();
    let end = tokio::time::Instant::now() + window;
    while let Ok(Ok(event)) = tokio::time::timeout_at(end, rx.recv()).await {
        if let EventData::AgentWorktreeState(held) = event.data
            && held.id == id
        {
            seen.push(serde_json::to_value(held.state).unwrap());
        }
    }
    seen
}

fn project_files(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push((path.clone(), std::fs::read(&path).unwrap_or_default()));
            }
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn oc8788a_an_edit_sends_one_state_event_within_1s() {
    let (bin, log) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let git = counting_git(bin.path(), &log.path().join("git.log"));
    let f = Fixture::in_git_project("sleep 30", git);
    let (id, path) = on(&f).await;
    assert_eq!(state(&f, &id).await["dirty"], false);

    let mut rx = f.bus.subscribe();
    std::fs::write(path.join("edit.txt"), "x").unwrap();
    let seen = state_events(&mut rx, &id, Duration::from_secs(1)).await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["dirty"], true);
    assert!(
        state_events(&mut rx, &id, Duration::from_millis(800))
            .await
            .is_empty()
    );
    assert_eq!(state(&f, &id).await["dirty"], true);
}

#[tokio::test]
async fn oc8788a_a_change_elsewhere_recomputes_nothing() {
    let (bin, log) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let log = log.path().join("git.log");
    let f = Fixture::in_git_project("sleep 30", counting_git(bin.path(), &log));
    let (id, _path) = on(&f).await;
    state(&f, &id).await;
    settled().await;
    let mut rx = f.bus.subscribe();
    let before = calls(&log);

    std::fs::write(f.dir.path().join("elsewhere.txt"), "x").unwrap();
    std::fs::create_dir_all(f.dir.path().join("target/debug")).unwrap();
    std::fs::write(f.dir.path().join("target/debug/out"), "x").unwrap();
    assert!(
        state_events(&mut rx, &id, Duration::from_secs(1))
            .await
            .is_empty()
    );
    assert_eq!(calls(&log), before);
}

#[tokio::test]
async fn oc8788b_sixty_quiet_seconds_start_no_git_process() {
    let (bin, log) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let log = log.path().join("git.log");
    let f = Fixture::in_git_project("sleep 30", counting_git(bin.path(), &log));
    let mut ids = Vec::new();
    for _ in 0..3 {
        ids.push(on(&f).await.0);
    }
    for id in &ids {
        state(&f, id).await;
    }
    settled().await;
    let mut rx = f.bus.subscribe();
    let before = calls(&log);

    tokio::time::sleep(Duration::from_secs(7)).await;
    for id in &ids {
        state(&f, id).await;
    }
    assert_eq!(calls(&log), before);
    for id in &ids {
        assert!(
            state_events(&mut rx, id, Duration::from_millis(10))
                .await
                .is_empty()
        );
    }
}

#[tokio::test]
async fn oc8788c_a_state_read_writes_no_file_and_starts_no_wt_refresh() {
    let (bin, log) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let log = log.path().join("git.log");
    let f = Fixture::in_git_project("sleep 30", counting_git(bin.path(), &log));
    let (id, _path) = on(&f).await;
    state(&f, &id).await;
    settled().await;
    let (files, before) = (project_files(f.dir.path()), calls(&log));

    for _ in 0..5 {
        state(&f, &id).await;
    }
    assert_eq!(project_files(f.dir.path()), files);
    assert_eq!(calls(&log), before);
}
