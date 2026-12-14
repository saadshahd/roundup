use super::{
    Run, agents, git_out, picture, rail_ids, repository, unsaved_work, wait_gone, wait_launched,
};
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

#[allow(clippy::disallowed_methods)]
fn failing_remove(project: &Path, undo: &str) {
    repository(project);
    let real = std::env::var("PATH")
        .unwrap()
        .split(':')
        .map(|dir| Path::new(dir).join("git"))
        .find(|candidate| candidate.is_file())
        .unwrap();
    let bin = project.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let shim = bin.join("git");
    std::fs::write(
        &shim,
        format!(
            "#!/bin/sh\nif [ \"$1\" = worktree ] && [ \"$2\" = remove ]; then\n  eval target=\\${{$#}}\n  {undo}\n  echo \"fatal: '$target' is not a working tree\" >&2\n  exit 128\nfi\nexec {} \"$@\"\n",
            real.display(),
            undo = undo,
        ),
    )
    .unwrap();
    std::fs::set_permissions(&shim, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

fn saved_tree_files(project: &Path) -> (String, String) {
    let refs = git_out(
        project,
        &["for-each-ref", "--format=%(refname)", "refs/roundup/saved"],
    );
    let saved = refs.lines().next().expect("a saved ref").to_owned();
    (
        git_out(project, &["show", &format!("{saved}:kept.txt")]),
        git_out(project, &["show", &format!("{saved}:fresh.txt")]),
    )
}

async fn settle(run: &Run, id: &str, present: bool) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while rail_ids(run).await.contains(&id.to_owned()) != present {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "row never settled"
        );
        tick.tick().await;
    }
}

#[tokio::test]
async fn af8717m_a_delete_that_fails_after_the_folder_went_is_not_a_failure() {
    let run = Run::start_with(|dir| {
        failing_remove(
            dir,
            r#"rm -rf "$target" "$(dirname "$target")"/.roundup-removing-*"#,
        )
    })
    .await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    wait_launched(&folder).await;
    unsaved_work(&folder);

    run.user
        .request("rail.remove", json!({"id": id, "operation": "chosen"}))
        .await
        .unwrap();
    wait_gone(std::slice::from_ref(&folder), Duration::from_secs(10)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
    let project = run.dir.path();
    assert_eq!(
        saved_tree_files(project),
        ("unstaged edit".into(), "new file".into())
    );
    assert!(!git_out(project, &["worktree", "list"]).contains(folder.to_str().unwrap()));
}

#[tokio::test]
async fn af8717m_a_delete_that_fails_before_the_folder_went_returns_the_row() {
    let run = Run::start_with(|dir| failing_remove(dir, "")).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    wait_launched(&folder).await;
    unsaved_work(&folder);
    let before = picture(&folder);

    run.user
        .request("rail.remove", json!({"id": id, "operation": "chosen"}))
        .await
        .unwrap();
    settle(&run, id, false).await;
    settle(&run, id, true).await;

    assert_eq!(picture(&folder), before);
    assert_eq!(
        saved_tree_files(run.dir.path()),
        ("unstaged edit".into(), "new file".into())
    );
}

#[tokio::test]
async fn af8717m_a_registration_pruned_meanwhile_does_not_bring_the_row_back() {
    let run = Run::start_with(|dir| failing_remove(dir, "git worktree prune")).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    wait_launched(&folder).await;
    unsaved_work(&folder);

    run.user
        .request("rail.remove", json!({"id": id, "operation": "chosen"}))
        .await
        .unwrap();
    wait_gone(std::slice::from_ref(&folder), Duration::from_secs(10)).await;
    tokio::time::sleep(Duration::from_secs(2)).await;

    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
    assert_eq!(
        saved_tree_files(run.dir.path()),
        ("unstaged edit".into(), "new file".into())
    );
}
