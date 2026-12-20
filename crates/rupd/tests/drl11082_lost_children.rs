#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use rpc::Client;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn repository(dir: &Path) {
    std::fs::write(dir.join("seed.txt"), "seed\n").unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "seed"]);
}

struct Made {
    door: String,
    children: Vec<Child>,
}

struct Child {
    id: String,
    name: String,
    folder: PathBuf,
}

async fn children(run: &Run) -> Made {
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
    let mut made = Vec::new();
    for n in 0..3 {
        let name = format!("builder{n}");
        let node = caller
            .request(
                "agent.spawn",
                json!({"name":name,"cwd":run.dir.path(),"role":"job"}),
            )
            .await
            .unwrap();
        let folder = PathBuf::from(node["worktree"]["path"].as_str().unwrap());
        made.push(Child {
            id: node["id"].as_str().unwrap().to_owned(),
            name,
            folder,
        });
    }
    for child in &made {
        wait_launched(&child.folder).await;
        wait_conversation(&run.user, &child.id).await;
        std::fs::write(child.folder.join("seed.txt"), "edited\n").unwrap();
        std::fs::write(child.folder.join("fresh.txt"), format!("new {}", child.id)).unwrap();
    }
    Made {
        door: door["id"].as_str().unwrap().to_owned(),
        children: made,
    }
}

async fn received(folder: &Path) -> String {
    tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let text: String = std::fs::read_dir(folder)
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("received-"))
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .collect();
            if text.contains("restart: programs not reattached") {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Door was told of the restart")
}

async fn note_received(folder: &Path) -> String {
    tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let text: String = std::fs::read_dir(folder)
                .unwrap()
                .flatten()
                .filter(|entry| entry.file_name().to_string_lossy().starts_with("received-"))
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .collect();
            if text.contains("continue") {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Door took up the note")
}

fn persistent(dir: &Path) {
    std::fs::create_dir_all(dir.join("core-tmp")).unwrap();
    std::fs::write(dir.join("core-tmp/herdr-core-persist"), "").unwrap();
    repository(dir);
}

fn program_of(folder: &Path) -> u32 {
    std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("launches-"))
        .find_map(|entry| {
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let line = text.lines().last()?;
            serde_json::from_str::<Value>(line).ok()?["pid"]
                .as_u64()
                .map(|pid| pid as u32)
        })
        .expect("the child's program is recorded")
}

async fn tell_door(run: &Run, door: &str) -> PathBuf {
    let started = run
        .user
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let folder = PathBuf::from(started["worktree"]["path"].as_str().unwrap());
    run.user
        .request(
            "message.send",
            json!({"to": door, "kind": "note", "body": "continue"}),
        )
        .await
        .unwrap();
    folder
}

async fn wait_launched(folder: &Path) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !std::fs::read_dir(folder).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("launches-")
        }) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the child launched");
}

async fn wait_conversation(user: &Client, id: &str) {
    tokio::time::timeout(Duration::from_secs(20), async {
        while !tree(user)
            .await
            .iter()
            .any(|n| n["id"] == id && n["has_conversation"] == true)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the child's conversation was recorded");
}

async fn tree(user: &Client) -> Vec<Value> {
    user.request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn restarted(run: Run) -> Run {
    let Run {
        mut daemon,
        dir,
        data,
        ..
    } = run;
    daemon.leave_survivors();
    drop(daemon);
    let daemon = child_run::launch(dir.path(), data.path());
    let user = Arc::new(Client::connect(&daemon.socket).await.unwrap());
    Run {
        daemon,
        dir,
        data,
        user,
        child: String::new(),
        door: None,
        terminal: Value::Null,
        attempt: Value::Null,
    }
}

#[tokio::test]
async fn drl11082a_a_restart_keeps_an_unreattachable_child_row_worktree_and_resume() {
    let run = Run::start_with(repository).await;
    let made = children(&run).await.children;

    let run = restarted(run).await;
    let ids: Vec<&str> = made.iter().map(|child| child.id.as_str()).collect();
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let rows = tree(&run.user).await;
            let ready = ids.iter().all(|id| {
                rows.iter()
                    .any(|n| n["id"] == *id && n["can_resume"] == true)
            });
            let saved = ids.iter().all(|id| {
                std::process::Command::new("git")
                    .current_dir(run.dir.path())
                    .args(["rev-parse", "--verify", &format!("refs/roundup/saved/{id}")])
                    .output()
                    .is_ok_and(|out| out.status.success())
            });
            if ready && saved {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        let refs = git(run.dir.path(), &["for-each-ref", "refs/roundup"]);
        panic!("not every child offered Resume with its work saved: {refs}");
    });

    let rows = tree(&run.user).await;
    for child in &made {
        let node = rows.iter().find(|n| n["id"] == child.id.as_str());
        let node = node.unwrap_or_else(|| panic!("{} left the Rail", child.name));
        assert!(
            node["can_resume"] == true,
            "{} offers Resume: {node}",
            child.name
        );
        assert!(child.folder.is_dir(), "{} lost its folder", child.name);
        let saved = format!("refs/roundup/saved/{}", child.id);
        git(run.dir.path(), &["rev-parse", "--verify", &saved]);
        let held = git(run.dir.path(), &["ls-tree", "-r", "--name-only", &saved]);
        assert!(held.contains("fresh.txt"), "{held}");
    }
    for child in &made {
        run.user
            .request("agent.resume", json!({"id": child.id}))
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(child.folder.join("fresh.txt")).unwrap(),
            format!("new {}", child.id)
        );
        assert_eq!(
            std::fs::read_to_string(child.folder.join("seed.txt")).unwrap(),
            "edited\n"
        );
    }
}

#[tokio::test]
async fn drl11082b_the_restart_note_names_each_unreattached_child() {
    let run = Run::start_with(persistent).await;
    let made = children(&run).await;
    let lost = &made.children[0];
    let status = std::process::Command::new("kill")
        .args(["-9", &program_of(&lost.folder).to_string()])
        .status()
        .unwrap();
    assert!(status.success());
    tokio::time::sleep(Duration::from_secs(1)).await;

    let run = restarted(run).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let folder = tell_door(&run, &made.door).await;

    let note = received(&folder).await;
    let section = &note[note.find("restart: programs not reattached").unwrap()..];
    let line = section
        .lines()
        .find(|line| line.contains(&lost.name))
        .unwrap_or_else(|| panic!("{} is not named: {section}", lost.name));
    assert!(line.contains(&lost.id), "{line}");
    assert!(line.contains(&lost.folder.display().to_string()), "{line}");
    assert!(line.contains("Resume is offered"), "{line}");
    let named: Vec<&str> = section
        .split("\\n")
        .take_while(|entry| entry.starts_with("- ") || entry.contains("not reattached"))
        .filter(|entry| entry.starts_with("- "))
        .collect();
    assert_eq!(named.len(), 1, "{section}");
    for kept in &made.children[1..] {
        assert!(
            !named[0].contains(&kept.name) && !named[0].starts_with(&format!("- {} ", kept.id)),
            "{} was named: {section}",
            kept.name
        );
    }
    assert!(!section.contains("seed.txt"), "{section}");
}

#[tokio::test]
async fn drl11082b_a_restart_that_loses_no_child_writes_no_such_line() {
    let run = Run::start_with(persistent).await;
    let made = children(&run).await;

    let run = restarted(run).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    let folder = tell_door(&run, &made.door).await;

    let note = note_received(&folder).await;
    assert!(!note.contains("programs not reattached"), "{note}");
}
