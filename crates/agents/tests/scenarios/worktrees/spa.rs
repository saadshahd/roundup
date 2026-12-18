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

fn ending_script(ctl: &Path) -> String {
    let ctl = ctl.display();
    format!(
        "case \"$*\" in *--resume*) exec sleep 30;; esac\n\
         b=$(git rev-parse --abbrev-ref HEAD | tr / _)\n\
         if [ -e {ctl}/done-$b ]; then exec sleep 30; fi\n\
         until [ -e {ctl}/go ]; do sleep 0.02; done\n\
         touch {ctl}/done-$b\n\
         case $b in hum_110) exit 0;; hum_111) exit 129;; hum_112) kill -9 $$;; *) exit 0;; esac"
    )
}

#[tokio::test]
async fn wl10755b_agents_that_end_together_keep_their_uncommitted_work() {
    let ctl = tempfile::tempdir().unwrap();
    let tools = tempfile::tempdir().unwrap();
    let git = wrapped_git(
        tools.path(),
        &format!(
            "F=$(cat '{ctl}/failid' 2>/dev/null)\n\
             if [ -n \"$F\" ]; then case \"$*\" in *\"refs/roundup/saved/$F\"*) echo fake failure >&2; exit 1;; esac; fi\n\
             exec \"$REAL\" \"$@\"",
            ctl = ctl.path().display()
        ),
    );
    let f = Fixture::in_git_project(&ending_script(ctl.path()), git);
    std::fs::write(f.dir.path().join(".roundup/spare.json"), r#"{"count": 4}"#).unwrap();
    let mut agents = Vec::new();
    for (branch, conversation) in [
        ("hum/110", "11111111-1111-1111-1111-111111111110"),
        ("hum/111", "11111111-1111-1111-1111-111111111111"),
        ("hum/112", "11111111-1111-1111-1111-111111111112"),
        ("hum/113", "11111111-1111-1111-1111-111111111113"),
    ] {
        let (node, folder) = taken_dirty(&f, branch).await;
        f.session_start(&node.id, conversation, "startup")
            .await
            .unwrap();
        agents.push((node, folder));
    }
    let (failing, failing_folder) = agents.pop().unwrap();
    std::fs::write(ctl.path().join("failid"), &failing.id).unwrap();

    std::fs::write(ctl.path().join("go"), "").unwrap();
    crate::common::until_holds("the saved Agents' folders go", || {
        agents.iter().all(|(_, folder)| !folder.exists())
    })
    .await;
    f.agents.keep_spares().await;

    let tree = f.tree().await;
    for (node, _) in &agents {
        assert_eq!(
            saved_files(f.dir.path(), &node.id),
            ("unstaged edit".into(), "new file".into())
        );
        assert!(tree.iter().any(|n| n.id == node.id), "the row went");
    }
    assert!(failing_folder.join("fresh.txt").is_file());
    assert!(
        git_output(
            f.dir.path(),
            &[
                "for-each-ref",
                &format!("refs/roundup/saved/{}", failing.id)
            ]
        )
        .trim()
        .is_empty()
    );
    let f = std::sync::Arc::new(f);
    for (index, (node, folder)) in agents.iter().enumerate() {
        let conversation = format!("11111111-1111-1111-1111-11111111111{index}");
        let old = f.attempt(&node.id).await;
        let resuming = {
            let (f, id) = (std::sync::Arc::clone(&f), node.id.clone());
            tokio::spawn(async move { f.resume(&id).await })
        };
        f.until_attempt_changed(&node.id, &old).await;
        f.session_start(&node.id, &conversation, "resume")
            .await
            .unwrap();
        resuming.await.unwrap().unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("README.md")).unwrap(),
            "unstaged edit"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("fresh.txt")).unwrap(),
            "new file"
        );
    }
}
