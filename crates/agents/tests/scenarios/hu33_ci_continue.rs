use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agents::worktree::Git;
use agents::{CiAgent, CiLink, CiStops};
use contracts::agent::{Place, RailNode};
use rpc::{Ctx, RpcError};
use serde_json::json;

use crate::common::Fixture;

const SESSION: &str = "00000000-0000-4000-8000-000000000033";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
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

#[derive(Default)]
struct Stops(AtomicUsize);

#[async_trait::async_trait]
impl CiStops for Stops {
    async fn stop(&self, _: &Ctx, _: &CiLink) -> Result<(), RpcError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

async fn ci_agent(f: &Fixture) -> (String, tempfile::TempDir) {
    let project = f.dir.path();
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
    let runner = tempfile::tempdir().unwrap();
    git(
        runner.path(),
        &["clone", "-q", &origin.path().display().to_string(), "."],
    );
    git(runner.path(), &["checkout", "-q", "-b", "hum/t1"]);
    std::fs::write(runner.path().join("ci.txt"), "from ci\n").unwrap();
    git(runner.path(), &["add", "-A"]);
    git(runner.path(), &["commit", "-q", "-m", "ci"]);
    git(runner.path(), &["push", "-q", "origin", "hum/t1"]);
    let record = json!({
        "type": "user", "uuid": "00000000-0000-4000-8000-0000000000a1", "sessionId": SESSION,
        "cwd": project, "timestamp": time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339).unwrap(),
        "message": { "role": "user", "content": "from ci" },
    });
    git(runner.path(), &["checkout", "-q", "--orphan", "saved"]);
    git(runner.path(), &["rm", "-rfq", "."]);
    std::fs::write(
        runner.path().join(format!("{SESSION}.jsonl")),
        format!("{record}\n"),
    )
    .unwrap();
    git(runner.path(), &["add", "-A"]);
    git(runner.path(), &["commit", "-q", "-m", "conversation"]);
    git(
        runner.path(),
        &[
            "push",
            "-q",
            "origin",
            "HEAD:refs/roundup/conversations/run1/step",
        ],
    );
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
    (node.base.id, origin)
}

async fn node(f: &Fixture, id: &str) -> RailNode {
    f.tree().await.into_iter().find(|n| n.id == id).unwrap()
}

#[tokio::test]
async fn hu33_the_button_cancels_fetches_and_resumes_in_a_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, _origin) = ci_agent(&f).await;
    let stops = Arc::new(Stops::default());
    f.agents.ci_stop_slot().bind(stops.clone());
    assert!(!node(&f, &id).await.can_continue_here());

    f.agents.set_extension_on("hum", true).unwrap();
    f.agents
        .set_extension_setting("hum", "continueCiOnMac", &json!(true))
        .unwrap();
    assert!(node(&f, &id).await.can_continue_here());

    let (done, resumed) = tokio::join!(f.call("agent.continueHere", json!({"id": id})), async {
        let tree = f
            .until(|tree| tree.iter().any(|n| n.id != id && n.worktree().is_some()))
            .await;
        let resumed = tree
            .into_iter()
            .find(|n| n.id != id && n.worktree().is_some())
            .unwrap();
        for _ in 0..200 {
            if f.unprompted_session_start(&resumed.id, SESSION, "resume")
                .await
                .is_ok()
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        resumed
    });
    assert_eq!(done.unwrap()["id"], resumed.id);

    assert_eq!(stops.0.load(Ordering::SeqCst), 1);
    let worktree = resumed.worktree().unwrap();
    assert_eq!(
        std::fs::read_to_string(Path::new(&worktree.path).join("ci.txt")).unwrap(),
        "from ci\n"
    );
    assert_eq!(worktree.branch, "hum/t1");
    assert!(git(f.dir.path(), &["worktree", "list"]).contains(&worktree.path));
}
