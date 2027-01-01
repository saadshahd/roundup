use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use agents::worktree::Git;
use serde_json::json;

use crate::common::Fixture;
use crate::resume::CONVERSATION;

fn slow_save_git(tools: &std::path::Path) -> Git {
    let real = String::from_utf8(
        std::process::Command::new("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let wrapper = tools.join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nif [ \"$1\" = add ] && [ -n \"$GIT_INDEX_FILE\" ]; then sleep 3.5; fi\n\
             exec {} \"$@\"\n",
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools);
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    Git::with_path(path)
}

#[tokio::test]
async fn rm9142c_a_slow_save_after_the_reply_still_removes_the_agent() {
    let tools = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", slow_save_git(tools.path()));
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let a = f.spawn(None, None).await.unwrap();
    f.session_start(&a.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let folder = PathBuf::from(&a.worktree().unwrap().path);
    std::fs::write(folder.join("unsaved"), "mine\n").unwrap();
    let db = rusqlite::Connection::open(f.dir.path().join(".roundup/agents.db")).unwrap();
    db.execute_batch(include_str!(
        "../../../storage/migrations/project/0027-rail-deletions.sql"
    ))
    .unwrap();
    db.execute_batch(
        "CREATE TABLE deliverable_project (id TEXT); INSERT INTO deliverable_project VALUES ('p');",
    )
    .unwrap();
    drop(db);

    let (_, _, mut deferred) = f
        .agents
        .remove_deferred_with(
            contracts::Actor::user(),
            vec![a.id.clone()],
            "remove",
            |_, _| Ok(()),
        )
        .await
        .unwrap();
    deferred.finish().await.unwrap();

    assert!(!folder.exists());
    let saved = std::process::Command::new("git")
        .current_dir(f.dir.path())
        .args(["for-each-ref", "refs/roundup/saved"])
        .output()
        .unwrap();
    assert!(!saved.stdout.is_empty(), "the unsaved file is saved first");
}
