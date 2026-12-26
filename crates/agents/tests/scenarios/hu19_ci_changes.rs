use std::path::Path;

use agents::CiAgent;
use agents::worktree::Git;
use contracts::agent::Place;
use serde_json::json;

use crate::common::Fixture;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_owned()
}

#[tokio::test]
async fn hu19_changes_diffs_a_ci_agents_branch_without_a_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let project = f.dir.path();
    std::fs::write(project.join("seed.txt"), "a\n").unwrap();
    git(project, &["add", "-A"]);
    git(project, &["commit", "-q", "-m", "seed"]);
    let origin = tempfile::tempdir().unwrap();
    git(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
    git(
        project,
        &[
            "remote",
            "add",
            "origin",
            &origin.path().display().to_string(),
        ],
    );
    git(project, &["push", "-q", "origin", "main"]);
    git(project, &["fetch", "-q", "origin"]);
    git(project, &["remote", "set-head", "origin", "main"]);

    let runner = tempfile::tempdir().unwrap();
    let url = origin.path().display().to_string();
    git(runner.path(), &["clone", "-q", &url, "."]);
    git(runner.path(), &["checkout", "-q", "-b", "hum/t1"]);
    std::fs::write(runner.path().join("seed.txt"), "a\nb\n").unwrap();
    std::fs::write(runner.path().join("new.txt"), "n\n").unwrap();
    git(runner.path(), &["add", "-A"]);
    git(
        runner.path(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "ci",
        ],
    );
    git(runner.path(), &["push", "-q", "origin", "hum/t1"]);
    std::fs::write(project.join("later.txt"), "l\n").unwrap();
    git(project, &["add", "-A"]);
    git(project, &["commit", "-q", "-m", "later"]);
    git(project, &["push", "-q", "origin", "main"]);
    git(project, &["fetch", "-q", "origin"]);

    let (node, _) = f
        .agents
        .ci_agent(
            &f.ctx(),
            &CiAgent {
                agent: "run1/step",
                hold: "h",
                todo: 1,
                dir: "hum",
                place: Place::GithubCi {
                    repo: "acme/app".into(),
                    run: "1".into(),
                    branch: "hum/t1".into(),
                },
            },
            None,
        )
        .await
        .unwrap();
    let id = node.base.id;
    let status_before = git(project, &["status", "--porcelain"]);
    let worktrees_before = git(project, &["worktree", "list"]);

    let owned = f
        .call("agent.ownedChanges", json!({"id": id}))
        .await
        .unwrap();
    let files: Vec<_> = owned["groups"][0]["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap())
        .collect();
    assert_eq!(files, ["new.txt", "seed.txt"]);

    let compared = f
        .call(
            "agent.compareFile",
            json!({"id": id, "path": "seed.txt", "to": "branch"}),
        )
        .await
        .unwrap();
    assert_eq!(compared["new"]["text"], "a\nb\n");
    assert_eq!(compared["old"]["text"], "a\n");

    assert_eq!(git(project, &["status", "--porcelain"]), status_before);
    assert_eq!(git(project, &["worktree", "list"]), worktrees_before);
    assert!(!project.join("new.txt").exists());
}
