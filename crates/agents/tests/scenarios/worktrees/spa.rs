use super::provisioning::spawn_on;
use super::spare::{kept, ready};
use crate::common::status_of;

use super::*;

#[tokio::test]
async fn spa1_a_taken_spare_with_a_detached_head_is_never_removed() {
    let (f, _) = kept(Some(r#"{"count": 1}"#), None);
    f.agents.keep_spares().await;
    let node = spawn_on(&f, "step-1").await;
    let taken = PathBuf::from(node.worktree().unwrap().path);
    let files = git_output(&taken, &["ls-files"]);
    assert!(!files.trim().is_empty());
    git_output(&taken, &["checkout", "--detach"]);

    f.agents.keep_spares().await;

    assert!(taken.is_dir(), "the taken folder was removed");
    for file in files.lines() {
        assert!(taken.join(file).is_file(), "{file} vanished");
    }
    let pool = ready(&f);
    assert_eq!(pool.len(), 1, "{pool:?}");
    assert_ne!(pool[0].with_extension(""), taken);
}

#[tokio::test]
async fn spa2_a_prompt_to_a_starting_agent_is_queued_not_refused() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let node = f.spawn(None, None).await.unwrap();

    f.call("agent.prompt", json!({"id": node.id, "text": "do it"}))
        .await
        .unwrap();

    let inbox = f.until_inbox(1).await;
    assert_eq!(inbox, [(node.id.clone(), "do it".to_owned())]);
    let tree = f.tree().await;
    assert_eq!(status_of(&tree, &node.id).label, "starting");
}

#[tokio::test]
async fn spa3_a_spawn_after_a_git_deadline_still_delivers_its_prompt() {
    let tools = tempfile::tempdir().unwrap();
    let once = tools.path().join("hung");
    let git = wrapped_git(
        tools.path(),
        &format!(
            "if [ \"$1 $2\" = 'worktree add' ] && [ ! -e '{once}' ]; then touch '{once}'; exec sleep 30; fi\n\
             exec \"$REAL\" \"$@\"",
            once = once.display()
        ),
    )
    .with_bound(std::time::Duration::from_millis(500));
    let f = Fixture::in_git_project("sleep 30", git);
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let params = json!({"cwd": cwd, "worktree": {"branch": "step-1"}});
    f.call("agent.spawn", params).await.unwrap_err();
    assert!(
        git_output(f.dir.path(), &["branch", "--list", "step-1"])
            .trim()
            .is_empty()
    );
    assert!(
        git_output(f.dir.path(), &["for-each-ref", "refs/roundup/provisioning"])
            .trim()
            .is_empty()
    );
    assert!(f.tree().await.is_empty(), "the failed spawn left a row");

    let params = json!({"cwd": cwd, "worktree": {"branch": "step-2"}, "prompt": "go"});
    let node: RailNode =
        serde_json::from_value(f.call("agent.spawn", params).await.unwrap()).unwrap();

    crate::steer::signal(&f, &node.id, "SessionStart").await;
    let inbox = f.until_inbox(1).await;
    assert_eq!(inbox[0].0, node.id);
    assert!(inbox[0].1.contains("go"));
}

fn dirty(folder: &Path) {
    std::fs::write(folder.join("README.md"), "unstaged edit").unwrap();
    std::fs::write(folder.join("fresh.txt"), "new file").unwrap();
}

fn saved_files(project: &Path, id: &str) -> (String, String) {
    let saved = format!("refs/roundup/saved/{id}");
    (
        git_output(project, &["show", &format!("{saved}:README.md")]),
        git_output(project, &["show", &format!("{saved}:fresh.txt")]),
    )
}

async fn taken_dirty(f: &Fixture, branch: &str) -> (RailNode, PathBuf) {
    f.agents.keep_spares().await;
    let node = spawn_on(f, branch).await;
    let folder = PathBuf::from(node.worktree().unwrap().path);
    assert!(
        folder.to_string_lossy().contains("spare"),
        "not a taken Spare: {folder:?}"
    );
    dirty(&folder);
    (node, folder)
}

#[tokio::test]
async fn wl10755a_a_taken_spare_removal_saves_before_the_delete_whatever_it_does() {
    let (f, _) = kept(Some(r#"{"count": 1}"#), None);
    let (node, folder) = taken_dirty(&f, "hum/107").await;

    f.call("rail.remove", json!({"id": node.id})).await.unwrap();
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(50));
    for _ in 0..100 {
        if !folder.exists() {
            break;
        }
        tick.tick().await;
    }

    assert_eq!(
        saved_files(f.dir.path(), &node.id),
        ("unstaged edit".into(), "new file".into())
    );
}

#[tokio::test]
async fn wl10755b_agents_that_end_together_keep_their_uncommitted_work() {
    let (f, _) = kept(Some(r#"{"count": 1}"#), None);
    let (node, folder) = taken_dirty(&f, "hum/110").await;
    let git = agents::worktree::Git::from_env();
    let worktree = agents::worktree::Worktree::of(&node.id, &node.worktree().unwrap(), None);

    let aside = git.release_ended(f.dir.path(), &worktree).unwrap();
    if let Some(aside) = aside {
        agents::worktree::delete_aside(&aside).unwrap();
    }

    assert!(!folder.exists());
    assert_eq!(
        saved_files(f.dir.path(), &node.id),
        ("unstaged edit".into(), "new file".into())
    );
}
