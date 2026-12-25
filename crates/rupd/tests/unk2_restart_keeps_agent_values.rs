use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use crate::in_process::{HOLDS_ITS_TERMINAL, Served};

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "{args:?}");
}

async fn wrote(project: &Path) -> (Served, String) {
    git(project, &["init", "-q", "-b", "main"]);
    std::fs::write(
        project.join(".gitignore"),
        "data\nfake-claude\nrup*\n*.json\n",
    )
    .unwrap();
    git(project, &["add", ".gitignore"]);
    git(project, &["commit", "-q", "-m", "base"]);
    let served = Served::start(project, HOLDS_ITS_TERMINAL, || 1).await;
    let parent = served.workstream("work").await;
    let made = served
        .call(
            "agent.spawn",
            json!({"name": "writer", "parent": parent, "cwd": project}),
        )
        .await;
    let id = made["id"].as_str().unwrap().to_owned();
    let file = project.join("made.txt");
    std::fs::write(&file, "one\n").unwrap();
    served
        .signal(
            &id,
            json!({"hook_event_name": "PostToolUse", "tool_name": "Write",
                "tool_use_id": "w1", "cwd": project, "tool_input": {"file_path": file}}),
        )
        .await;
    (served, id)
}

#[tokio::test]
async fn unk2_an_agents_changes_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap();
    let (first, id) = wrote(&project).await;
    let params = json!({"id": id});
    let before: Value = first.call("agent.ownedChanges", params.clone()).await;
    assert_eq!(
        before["groups"][0]["files"][0]["path"], "made.txt",
        "{before}"
    );
    first.stop().await;

    let second = Served::start(&project, HOLDS_ITS_TERMINAL, || 1).await;
    assert_eq!(second.call("agent.ownedChanges", params).await, before);
    second.stop().await;
}

#[tokio::test]
async fn unk2_posted_changes_marks_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap();
    let (first, id) = wrote(&project).await;
    first
        .as_agent(&id)
        .await
        .request(
            "agent.postSpots",
            json!({"id": id, "source": "oxlint",
                "spots": [{"path": "made.txt", "start": 1, "end": 1, "message": "look here"}]}),
        )
        .await
        .unwrap();
    let owned = first.call("agent.ownedChanges", json!({"id": id})).await;
    let group = &owned["groups"][0];
    let params = json!({"id": id, "group": {"repo": group["repo"], "branch": group["branch"],
        "checkout": group["checkout"], "base_commit": group["base_commit"]}});
    let before = first.call("agent.spots", params.clone()).await;
    assert_eq!(before["spots"][0]["message"], "look here", "{before}");
    first.stop().await;

    let second = Served::start(&project, HOLDS_ITS_TERMINAL, || 1).await;
    assert_eq!(second.call("agent.spots", params).await, before);
    second.stop().await;
}
