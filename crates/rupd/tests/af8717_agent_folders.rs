#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "af8717_agent_folders/delete_failures.rs"]
mod delete_failures;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "af8717_agent_folders/folder_states.rs"]
mod folder_states;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use rpc::Client;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn repository(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "seed",
        ],
    );
}

fn git_out(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn unsaved_work(folder: &Path) {
    std::fs::write(folder.join("kept.txt"), "one").unwrap();
    git(folder, &["add", "kept.txt"]);
    git(
        folder,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "ahead",
        ],
    );
    std::fs::write(folder.join("kept.txt"), "unstaged edit").unwrap();
    std::fs::write(folder.join("staged.txt"), "staged").unwrap();
    git(folder, &["add", "staged.txt"]);
    std::fs::write(folder.join("fresh.txt"), "new file").unwrap();
}

fn picture(folder: &Path) -> (String, String, Vec<String>) {
    let bytes = ["kept.txt", "staged.txt", "fresh.txt"]
        .map(|name| std::fs::read_to_string(folder.join(name)).unwrap())
        .to_vec();
    (
        git_out(folder, &["status", "--porcelain"]),
        git_out(folder, &["log", "--format=%s", "main..HEAD"]),
        bytes,
    )
}

#[tokio::test]
async fn af8717a_remove_never_refuses_for_unlanded_work() {
    let run = Run::start_with(repository).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    unsaved_work(Path::new(node["worktree"]["path"].as_str().unwrap()));

    run.user
        .request("rail.remove", json!({"id": id}))
        .await
        .unwrap();

    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
}

#[tokio::test]
async fn af8717d_the_folder_and_its_build_output_go_after_the_reply() {
    let run = Run::start_with(|dir| {
        repository(dir);
        std::fs::write(dir.join(".git/info/exclude"), "target\n").unwrap();
    })
    .await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    large(&node);

    let asked = Instant::now();
    run.user
        .request("rail.remove", json!({"id": id}))
        .await
        .unwrap();

    assert!(asked.elapsed() < Duration::from_millis(500));
    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
    wait_gone(&[folder], Duration::from_secs(10)).await;
}

#[tokio::test]
async fn af8717c_restore_returns_the_same_files_after_the_delete() {
    let run = Run::start_with(repository).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    wait_launched(&folder).await;
    unsaved_work(&folder);
    let before = picture(&folder);

    let removed = run
        .user
        .request("rail.remove", json!({"id": id, "operation": "chosen"}))
        .await
        .unwrap();
    wait_gone(std::slice::from_ref(&folder), Duration::from_secs(10)).await;
    run.user
        .request("rail.restore", removed["deletion"].clone())
        .await
        .unwrap();

    assert!(rail_ids(&run).await.contains(&id.to_owned()));
    assert_eq!(picture(&folder), before);
}

#[tokio::test]
async fn af8717h_removing_unsaved_work_shows_nothing_and_undo_returns_it() {
    let run = Run::start_with(repository).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    wait_launched(&folder).await;
    unsaved_work(&folder);
    let before = picture(&folder);

    let removed = run
        .user
        .request("rail.remove", json!({"id": id, "operation": "chosen"}))
        .await
        .unwrap();
    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
    wait_gone(std::slice::from_ref(&folder), Duration::from_secs(10)).await;
    run.user
        .request("rail.restore", removed["deletion"].clone())
        .await
        .unwrap();

    assert_eq!(picture(&folder), before);
}

async fn agents(run: &Run, count: usize) -> Vec<Value> {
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
    let mut nodes = Vec::new();
    for n in 0..count {
        nodes.push(
            caller
                .request(
                    "agent.spawn",
                    json!({"name":format!("builder{n}"),"cwd":run.dir.path(),"role":"job"}),
                )
                .await
                .unwrap(),
        );
    }
    nodes
}

fn large(node: &Value) -> std::path::PathBuf {
    let target = Path::new(node["worktree"]["path"].as_str().unwrap()).join("target");
    std::fs::create_dir_all(&target).unwrap();
    for n in 0..15 {
        std::fs::File::create(target.join(format!("blob{n}")))
            .unwrap()
            .set_len(100 << 20)
            .unwrap();
    }
    target
}

async fn rail_ids(run: &Run) -> Vec<String> {
    run.user
        .request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn wait_launched(folder: &Path) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while !std::fs::read_dir(folder).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("launches-")
    }) {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{folder:?} never launched"
        );
        tick.tick().await;
    }
}

async fn wait_gone(paths: &[std::path::PathBuf], within: Duration) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while paths.iter().any(|p| p.exists()) {
        assert!(started.elapsed() < within, "{paths:?} still there");
        tick.tick().await;
    }
}

fn slow_to_stop(dir: &Path, pids: &Path, linger: Option<u32>) {
    let fake = dir.join("claude");
    let source = std::fs::read_to_string(&fake).unwrap();
    let source = source.replace(
        "tty.setraw(0)\n",
        &format!(
            "tty.setraw(0)\nopen({:?}, 'a').write(str(os.getpid()) + '\\n')\n",
            pids.to_str().unwrap()
        ),
    );
    let exit_key = match linger {
        Some(secs) => format!("(time.sleep({secs}), os._exit(0))"),
        None => "None".to_owned(),
    };
    let patched = source.replace(
        "if data == b'\\x03':  # Claude Code's exit key\n        if os.path.isfile('exit-delay'): time.sleep(float(open('exit-delay').read()))\n        os._exit(0)",
        &format!("if data == b'\\x03':\n        {exit_key}"),
    );
    assert_ne!(patched, source, "the fake's exit key line moved");
    std::fs::write(&fake, patched).unwrap();
}

fn alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[tokio::test]
async fn ia8643d_removal_answers_before_the_stop_and_the_delete() {
    let pids = tempfile::NamedTempFile::new().unwrap();
    let run = Run::start_with(|dir| {
        repository(dir);
        std::fs::write(dir.join(".git/info/exclude"), "target\n").unwrap();
        slow_to_stop(dir, pids.path(), None);
    })
    .await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let worktree = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    large(&node);
    wait_started(pids.path(), 2).await;

    let asked = Instant::now();
    run.user
        .request("rail.remove", json!({"id": id, "operation": "ia8643d-1"}))
        .await
        .unwrap();
    assert!(asked.elapsed() < Duration::from_millis(500));
    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
    let last = std::fs::read_to_string(pids.path()).unwrap();
    let removed = last.lines().last().unwrap().to_owned();
    assert!(alive(&removed), "the stop runs after the reply");
    wait_programs_gone_of(&removed, Duration::from_secs(7)).await;
    wait_gone(&[worktree], Duration::from_secs(10)).await;
}

async fn wait_started(pids: &Path, count: usize) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while std::fs::read_to_string(pids)
        .unwrap_or_default()
        .lines()
        .count()
        < count
    {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "programs not started"
        );
        tick.tick().await;
    }
}

async fn wait_programs_gone_of(pid: &str, within: Duration) {
    let started = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while alive(pid) {
        assert!(started.elapsed() < within, "{pid} still running");
        tick.tick().await;
    }
}

#[tokio::test]
async fn ia8643e_a_selection_stops_its_agents_together() {
    let pids = tempfile::NamedTempFile::new().unwrap();
    let run = Run::start_with(|dir| {
        repository(dir);
        std::fs::write(dir.join(".git/info/exclude"), "target\n").unwrap();
        slow_to_stop(dir, pids.path(), Some(2));
    })
    .await;
    let nodes = agents(&run, 10).await;
    let ids: Vec<_> = nodes.iter().map(|n| n["id"].clone()).collect();
    let worktrees: Vec<_> = nodes
        .iter()
        .map(|n| {
            large(n);
            Path::new(n["worktree"]["path"].as_str().unwrap()).to_owned()
        })
        .collect();

    wait_started(pids.path(), 11).await;
    let asked = Instant::now();
    run.user
        .request(
            "rail.removeSelection",
            json!({"ids": ids, "operation": "ia8643e-1"}),
        )
        .await
        .unwrap();
    assert!(asked.elapsed() < Duration::from_millis(500));
    assert!(
        rail_ids(&run)
            .await
            .iter()
            .all(|id| !ids.contains(&json!(id)))
    );
    let text = std::fs::read_to_string(pids.path()).unwrap();
    let removed: Vec<_> = text.lines().skip(1).collect();
    assert_eq!(removed.len(), 10);
    let stops = Instant::now();
    for pid in &removed {
        wait_programs_gone_of(pid, Duration::from_secs(4)).await;
    }
    assert!(
        stops.elapsed() < Duration::from_secs(4),
        "the stops overlap"
    );
    wait_gone(&worktrees, Duration::from_secs(10)).await;
}

#[tokio::test]
async fn rm9142b_a_clean_landed_agent_removes_without_a_failure() {
    let run = Run::start_with(repository).await;
    let node = agents(&run, 1).await.remove(0);
    let id = node["id"].as_str().unwrap();
    let folder = Path::new(node["worktree"]["path"].as_str().unwrap()).to_owned();
    let mut events = Client::connect(&run.daemon.socket).await.unwrap();
    events.request("events.subscribe", json!({})).await.unwrap();

    run.user
        .request("rail.remove", json!({"id": id}))
        .await
        .unwrap();
    wait_gone(std::slice::from_ref(&folder), Duration::from_secs(10)).await;
    let mut heard = 0;
    let failed = tokio::time::timeout(Duration::from_secs(1), async {
        while let Some(event) = events.next_event().await {
            heard += 1;
            if matches!(event.data, contracts::EventData::RailRemovalFailed { .. }) {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false);

    assert!(heard > 0 && !failed);
    assert!(!rail_ids(&run).await.contains(&id.to_owned()));
}
