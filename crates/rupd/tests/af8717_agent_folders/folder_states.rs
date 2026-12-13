use super::child_run::{self, Run};
use rpc::Client;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
enum State {
    Clean,
    SwitchedBranch,
    Detached,
    Deleted,
    Unregistered,
    RecordedBranchDeleted,
    MidMerge,
    UnsavedWork,
    Locked,
}

const STATES: [State; 9] = [
    State::Clean,
    State::SwitchedBranch,
    State::Detached,
    State::Deleted,
    State::Unregistered,
    State::RecordedBranchDeleted,
    State::MidMerge,
    State::UnsavedWork,
    State::Locked,
];

const FILES: [&str; 4] = ["seed.txt", "kept.txt", "staged.txt", "fresh.txt"];

fn git_in(dir: &Path, args: &[&str]) -> std::process::Output {
    std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = git_in(dir, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn commit(folder: &Path, name: &str, text: &str) {
    std::fs::write(folder.join(name), text).unwrap();
    git(folder, &["add", name]);
    git(folder, &["commit", "-q", "-m", name]);
}

fn repository(dir: &Path) {
    std::fs::write(dir.join("seed.txt"), "seed\n").unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "seed"]);
}

fn build(state: State, project: &Path, folder: &Path, id: &str) -> Vec<String> {
    let own = format!("roundup/agent-{id}");
    match state {
        State::Clean => vec![],
        State::SwitchedBranch => {
            git(folder, &["switch", "-q", "-c", &format!("other-{id}")]);
            commit(folder, "kept.txt", "on other\n");
            vec![format!("other-{id}")]
        }
        State::Detached => {
            git(folder, &["switch", "-q", "--detach"]);
            commit(folder, "kept.txt", "detached\n");
            vec![]
        }
        State::Deleted => {
            commit(folder, "kept.txt", "committed, then the folder went\n");
            std::fs::remove_dir_all(folder).unwrap();
            vec![]
        }
        State::Unregistered => {
            commit(folder, "kept.txt", "committed\n");
            std::fs::write(folder.join("fresh.txt"), "new file\n").unwrap();
            let admin = PathBuf::from(git(
                folder,
                &["rev-parse", "--path-format=absolute", "--git-dir"],
            ));
            std::fs::remove_dir_all(admin).unwrap();
            assert!(!git(project, &["worktree", "list"]).contains(&own));
            vec![]
        }
        State::RecordedBranchDeleted => {
            git(folder, &["switch", "-q", "-c", &format!("moved-{id}")]);
            commit(folder, "kept.txt", "moved\n");
            git(project, &["branch", "-D", &own]);
            vec![format!("moved-{id}")]
        }
        State::MidMerge => {
            git(folder, &["switch", "-q", "-c", &format!("clash-{id}")]);
            commit(folder, "kept.txt", "theirs\n");
            git(folder, &["switch", "-q", &own]);
            commit(folder, "kept.txt", "ours\n");
            let merge = git_in(folder, &["merge", "-q", &format!("clash-{id}")]);
            assert!(!merge.status.success(), "the merge stops on a conflict");
            assert!(read(folder, "kept.txt").unwrap().contains("<<<<<<<"));
            vec![format!("clash-{id}")]
        }
        State::UnsavedWork => {
            commit(folder, "kept.txt", "one\n");
            std::fs::write(folder.join("kept.txt"), "unstaged edit\n").unwrap();
            std::fs::write(folder.join("staged.txt"), "staged\n").unwrap();
            git(folder, &["add", "staged.txt"]);
            std::fs::write(folder.join("fresh.txt"), "new file\n").unwrap();
            vec![]
        }
        State::Locked => {
            commit(folder, "kept.txt", "locked\n");
            git(
                project,
                &[
                    "worktree",
                    "lock",
                    "--reason",
                    "initializing",
                    folder.to_str().unwrap(),
                ],
            );
            vec![]
        }
    }
}

fn read(folder: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(folder.join(name)).ok()
}

#[derive(Debug, PartialEq)]
struct Picture {
    head: String,
    files: Vec<Option<String>>,
}

fn picture(folder: &Path, head: String) -> Picture {
    Picture {
        head,
        files: FILES.iter().map(|name| read(folder, name)).collect(),
    }
}

fn head_of(project: &Path, folder: &Path, branch: &str) -> String {
    let out = git_in(folder, &["rev-parse", "HEAD"]);
    if out.status.success() {
        return String::from_utf8(out.stdout).unwrap().trim().to_owned();
    }
    git(project, &["rev-parse", branch])
}

struct Agent {
    id: String,
    folder: PathBuf,
}

async fn ended_agent(run: &Run, caller: &Client) -> Agent {
    let node = caller
        .request(
            "agent.spawn",
            json!({"name":"builder","cwd":run.dir.path(),"role":"job"}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    let folder = PathBuf::from(node["worktree"]["path"].as_str().unwrap());
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    loop {
        let screen = run
            .user
            .request(
                "terminal.read",
                json!({"id": node["terminal_id"], "after": 0}),
            )
            .await
            .unwrap()["text"]
            .as_str()
            .unwrap()
            .to_owned();
        if screen.contains("READY") {
            break;
        }
        assert!(
            started.elapsed() < child_run::BOUND,
            "{id} never started: {screen}"
        );
        tick.tick().await;
    }
    until(run, &id, |n| n["has_conversation"] == json!(true)).await;
    run.user
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    until(run, &id, |n| n["can_resume"] == json!(true)).await;
    Agent { id, folder }
}

async fn node(run: &Run, id: &str) -> Option<Value> {
    run.user
        .request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(id))
        .cloned()
}

async fn until(run: &Run, id: &str, done: impl Fn(&Value) -> bool) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    loop {
        let found = node(run, id).await;
        if found.as_ref().is_some_and(&done) {
            return;
        }
        assert!(
            started.elapsed() < child_run::BOUND,
            "{id} never settled: {found:?}"
        );
        tick.tick().await;
    }
}

async fn caller(run: &Run) -> Client {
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
}

const REFUSALS: [&str; 7] = [
    "worktree_missing",
    "worktree_mismatched",
    "worktree_detached",
    "worktree_unregistered",
    "worktree_branch_missing",
    "belongs to another branch",
    "locked working tree",
];

fn accepted(state: State, call: &str, reply: Result<Value, rpc::RpcError>) -> Value {
    reply.unwrap_or_else(|err| {
        let named = REFUSALS.iter().find(|word| err.message.contains(*word));
        panic!("{call} refused {state:?} ({named:?}): {}", err.message)
    })
}

#[tokio::test]
async fn af8717i_resume_starts_in_every_folder_state() {
    let run = Run::start_with(repository).await;
    let caller = caller(&run).await;
    let project = run.dir.path();
    for state in STATES {
        let agent = ended_agent(&run, &caller).await;
        let own = format!("roundup/agent-{}", agent.id);
        let launches = agent.folder.join(format!("launches-{}.jsonl", agent.id));
        let started = read(
            &agent.folder,
            launches.file_name().unwrap().to_str().unwrap(),
        )
        .map_or(0, |text| text.lines().count());
        build(state, project, &agent.folder, &agent.id);
        let before = match state {
            State::Deleted => picture(&agent.folder, git(project, &["rev-parse", &own])),
            _ => picture(&agent.folder, head_of(project, &agent.folder, &own)),
        };
        let recorded = node(&run, &agent.id).await.unwrap()["worktree"]["branch"].clone();

        let reply = accepted(
            state,
            "agent.resume",
            run.user
                .request("agent.resume", json!({"id": agent.id}))
                .await,
        );

        let after = picture(&agent.folder, git(&agent.folder, &["rev-parse", "HEAD"]));
        let files = match state {
            State::Deleted => Picture {
                files: FILES
                    .iter()
                    .map(|name| {
                        let out = git_in(project, &["show", &format!("{own}:{name}")]);
                        out.status
                            .success()
                            .then(|| String::from_utf8(out.stdout).unwrap())
                    })
                    .collect(),
                ..before
            },
            _ => before,
        };
        assert_eq!(after, files, "{state:?}: the same commit and files");
        let on = git_in(&agent.folder, &["symbolic-ref", "--short", "-q", "HEAD"]);
        let branch = &reply["worktree"]["branch"];
        if on.status.success() {
            let on = String::from_utf8(on.stdout).unwrap();
            assert_eq!(
                branch,
                on.trim(),
                "{state:?}: the record follows the folder"
            );
        } else {
            assert_eq!(
                branch, &recorded,
                "{state:?}: a detached folder keeps its record"
            );
        }
        let launched = read(
            &agent.folder,
            launches.file_name().unwrap().to_str().unwrap(),
        )
        .map_or(0, |text| text.lines().count());
        assert!(
            launched > started || matches!(state, State::Deleted),
            "{state:?}: the Agent started in its folder"
        );
        assert!(launches.exists(), "{state:?}: the Agent runs in its folder");
        run.user
            .request("agent.stop", json!({"id": agent.id}))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn af8717j_remove_and_undo_in_every_folder_state() {
    let run = Run::start_with(repository).await;
    let caller = caller(&run).await;
    let project = run.dir.path();
    for state in STATES {
        let agent = ended_agent(&run, &caller).await;
        let own = format!("roundup/agent-{}", agent.id);
        let made = build(state, project, &agent.folder, &agent.id);
        let before = match state {
            State::Deleted => Picture {
                head: git(project, &["rev-parse", &own]),
                files: vec![],
            },
            _ => picture(&agent.folder, head_of(project, &agent.folder, &own)),
        };
        let main = git(project, &["rev-parse", "main"]);

        let removed = accepted(
            state,
            "rail.remove",
            run.user
                .request(
                    "rail.remove",
                    json!({"id": agent.id, "operation": format!("af8717j-{}", agent.id)}),
                )
                .await,
        );

        assert!(
            node(&run, &agent.id).await.is_none(),
            "{state:?}: the row left"
        );
        let started = Instant::now();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let own_ref = format!("refs/heads/{own}");
        while agent.folder.exists()
            || git_in(project, &["rev-parse", "--verify", "-q", &own_ref])
                .status
                .success()
        {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "{state:?}: folder or branch stays"
            );
            tick.tick().await;
        }
        let saved = format!("refs/roundup/saved/{}", agent.id);
        if before.head != main {
            let held = git_in(
                project,
                &["merge-base", "--is-ancestor", &before.head, &saved],
            );
            assert!(
                held.status.success(),
                "{state:?}: the saved ref holds every commit"
            );
        }
        let heads = git(
            project,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        );
        for branch in &made {
            assert!(
                heads.lines().any(|b| b == branch),
                "{state:?}: {branch} stays"
            );
        }

        run.user
            .request("rail.restore", removed["deletion"].clone())
            .await
            .unwrap();

        assert!(
            node(&run, &agent.id).await.is_some(),
            "{state:?}: the row is back"
        );
        let head = git(&agent.folder, &["rev-parse", "HEAD"]);
        let back = match state {
            State::Deleted => Picture {
                head,
                files: vec![],
            },
            _ => picture(&agent.folder, head),
        };
        assert_eq!(
            back, before,
            "{state:?}: Undo returns the same commit and files"
        );
        assert_eq!(git(project, &["rev-parse", "main"]), main);
    }
}
