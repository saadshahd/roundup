#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]

#[path = "e2e/daemon.rs"]
mod daemon;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use daemon::{Project, rail_tree, start_in};
use serde_json::{Value, json};

fn listing(root: &Path) -> BTreeSet<PathBuf> {
    fn walk(root: &Path, dir: &Path, into: &mut BTreeSet<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if relative == Path::new(".git") || relative == Path::new("rupd.sock") {
                continue;
            }
            into.insert(relative);
            if path.is_dir() && !path.is_symlink() {
                walk(root, &path, into);
            }
        }
    }
    let mut paths = BTreeSet::new();
    walk(root, root, &mut paths);
    paths
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    std::fs::write(dir.path().join("README.md"), "hello\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "first",
        ],
    );
    dir
}

fn env_for(data: &Path) -> Vec<(String, String)> {
    let config = data.join("claude-config");
    vec![
        (
            "CLAUDE_CONFIG_DIR".into(),
            config.to_string_lossy().into_owned(),
        ),
        ("GIT_CONFIG_GLOBAL".into(), "/dev/null".into()),
        ("GIT_CONFIG_NOSYSTEM".into(), "1".into()),
    ]
}

fn open(dir: tempfile::TempDir, data: tempfile::TempDir) -> Project {
    let env = env_for(data.path());
    let pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    start_in(dir, data, &pairs)
}

async fn work(project: &Project) -> Vec<String> {
    let client = project.client().await;
    let agent = project.spawn_agent(&client).await;
    let team = client
        .request(
            "rail.createWorkstream",
            json!({ "name": "team", "parent": null }),
        )
        .await
        .unwrap();
    client
        .request("rail.startDoor", json!({ "id": team["id"] }))
        .await
        .unwrap();
    client
        .request("todo.create", json!({ "title": "keep me" }))
        .await
        .unwrap();
    client
        .request("pad.setStorage", json!({ "files": true }))
        .await
        .unwrap();
    client
        .request("pad.create", json!({ "name": "notes", "text": "body" }))
        .await
        .unwrap();
    vec![agent.base.id]
}

async fn titles(project: &Project) -> Vec<String> {
    let todos = project
        .client()
        .await
        .request("todo.list", Value::Null)
        .await
        .unwrap();
    todos
        .as_array()
        .unwrap()
        .iter()
        .map(|todo| todo["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn n1_n2_a_git_project_with_worktrees_off_is_left_as_it_was() {
    let dir = repository();
    let before = listing(dir.path());
    let project = open(dir, tempfile::tempdir().unwrap());

    work(&project).await;

    assert_eq!(listing(project.dir.path()), before);
    assert_eq!(git(project.dir.path(), &["status", "--porcelain"]), "");
    let data = project.data_dir();
    for path in ["project.db", "pads/notes.md"] {
        assert!(
            data.join(path).is_file(),
            "{path} is not in {}",
            data.display()
        );
    }
    assert!(std::fs::read_dir(data.join("agents")).unwrap().count() > 0);
}

#[tokio::test]
async fn n2_a_folder_that_is_not_a_repository_gets_no_roundup_folder() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    let before = listing(dir.path());
    let project = open(dir, tempfile::tempdir().unwrap());

    work(&project).await;

    assert_eq!(listing(project.dir.path()), before);
}

#[tokio::test]
async fn dv2_retained_revision_n2_with_worktrees_on_only_the_worktree_folders_appear() {
    let dir = repository();
    let before = listing(dir.path());
    let mut project = open(dir, tempfile::tempdir().unwrap());
    project
        .client()
        .await
        .request("project.setWorktrees", json!({"on": true, "check": "true"}))
        .await
        .unwrap();

    let ids = work(&project).await;

    let tree = rail_tree(&project.client().await).await;
    let with_worktree: Vec<_> = tree
        .iter()
        .filter(|node| node.worktree().is_some())
        .map(|node| node.id.clone())
        .collect();
    assert!(ids.iter().all(|id| with_worktree.contains(id)));
    let new: BTreeSet<PathBuf> = listing(project.dir.path())
        .difference(&before)
        .cloned()
        .collect();
    assert_eq!(new, BTreeSet::new());
    assert_eq!(git(project.dir.path(), &["status", "--porcelain"]), "");

    let client = project.client().await;
    let db = rusqlite::Connection::open(project.data_dir().join("project.db")).unwrap();
    let before = pads::source(&db, "notes").unwrap().unwrap();
    let maker = project.client().await;
    maker
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":ids[0],"parent":null}}),
        )
        .await
        .unwrap();
    let pad=maker.request("deliverable.publish",json!({"key":"pad-retained","title":"Result","target":{"kind":"pad","name":"notes","incarnation":before.pad.incarnation,"revision":before.pad.revision}})).await.unwrap();
    let file=maker.request("deliverable.publish",json!({"key":"file-retained","title":"Result","target":{"kind":"file","path":"README.md"}})).await.unwrap();
    maker
        .request(
            "pad.write",
            json!({"name":"notes","text":"body revision two"}),
        )
        .await
        .unwrap();
    let before = pads::source(&db, "notes").unwrap().unwrap();

    let worktree = worktree_of(&client, &ids[0]).await;
    client
        .request("agent.stop", json!({"id":ids[0]}))
        .await
        .unwrap();
    assert_eq!(
        pads::source_state(&db, before.incarnation).unwrap(),
        pads::PadSourceState::Live(Box::new(before.clone()))
    );
    client
        .request("rail.remove", json!({"id":ids[0]}))
        .await
        .unwrap();
    assert!(!worktree.exists());
    assert_eq!(
        pads::source_state(&db, before.incarnation).unwrap(),
        pads::PadSourceState::Live(Box::new(before))
    );
    project.restart(&[]);
    let client = project.client().await;
    for (record, expected) in [(pad, "body"), (file, "hello\n")] {
        let id = json!({"project":record["project"],"id":record["id"]});
        assert_eq!(
            client.request("deliverable.get", id.clone()).await.unwrap()["maker"]["id"],
            ids[0]
        );
        let result = client.request("deliverable.resolve", id).await.unwrap();
        assert_eq!(
            std::fs::read_to_string(result["path"].as_str().unwrap()).unwrap(),
            expected
        );
    }
    assert_eq!(
        client
            .request("pad.read", json!({"name":"notes"}))
            .await
            .unwrap()["text"],
        "body revision two"
    );
}

fn refused(dir: &Path, data: &Path) -> (bool, String) {
    refused_with(dir, data, Duration::from_secs(10), |_| {})
}

struct Refused {
    child: Child,
}

impl Drop for Refused {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn refused_with(
    dir: &Path,
    data: &Path,
    bound: Duration,
    after_spawn: impl FnOnce(&mut Child),
) -> (bool, String) {
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rup")).with_file_name("rupd");
    let socket = dir.join("refused.sock");
    let mut command = Command::new(rupd);
    daemon::rupd_harness::isolate(
        &mut command,
        dir,
        dir,
        std::env::vars_os().map(|(name, _)| name),
    );
    let child = command
        .arg(dir)
        .env("RUPD_SOCKET", &socket)
        .env("ROUNDUP_DATA_DIR", data)
        .stderr(Stdio::piped())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let mut daemon = Refused { child };
    after_spawn(&mut daemon.child);
    let started = Instant::now();
    let status = loop {
        assert!(started.elapsed() <= bound, "refusing Daemon timed out");
        if let Some(status) = daemon.child.try_wait().unwrap() {
            break status;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let mut stderr = String::new();
    std::io::Read::read_to_string(&mut daemon.child.stderr.take().unwrap(), &mut stderr).unwrap();
    assert!(!socket.exists(), "a refusing Daemon accepted connections");
    (!status.success(), stderr)
}

#[tokio::test]
async fn n4_a_moved_project_opens_empty_and_moving_it_back_restores_it() {
    let mut project = open(tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    work(&project).await;
    project.crash();
    let old_key = project.data_dir();
    let held = listing(&old_key);
    let (here, there) = (project.dir.path().to_owned(), tempfile::tempdir().unwrap());
    let there_path = there.path().to_owned();
    std::fs::remove_dir(&there_path).unwrap();
    std::fs::rename(&here, &there_path).unwrap();
    let original = std::mem::replace(&mut project.dir, there);

    project.restart(&[]);

    assert_eq!(titles(&project).await, Vec::<String>::new());
    assert_ne!(project.data_dir(), old_key);
    assert_eq!(listing(&old_key), held);
    assert!(!there_path.join(".roundup").exists());
    project.crash();
    std::fs::rename(&there_path, &here).unwrap();
    project.dir = original;

    project.restart(&[]);

    assert_eq!(titles(&project).await, ["keep me"]);
}

fn assert_reaped(pid: u32) {
    let status = Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "Daemon {pid} remains alive or unreaped");
}

#[test]
fn n7_refused_launch_cleans_on_write_and_timeout_panic() {
    for write_failure in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let paths = [dir.path().to_owned(), data.path().to_owned()];
        let mut pid = None;
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            refused_with(dir.path(), data.path(), Duration::ZERO, |daemon| {
                pid = Some(daemon.id());
                if write_failure {
                    std::fs::write(data.path(), b"observer result").unwrap();
                }
            });
        }));
        assert!(result.is_err());
        assert_reaped(pid.unwrap());
        drop((dir, data));
        for path in paths {
            assert!(!path.exists());
        }
    }
}

#[tokio::test]
async fn n1_fallback_uses_a_nested_temporary_home() {
    let run = tempfile::tempdir().unwrap();
    let path = run.path().to_owned();
    let home = run.path().join("home");
    let xdg = run.path().join("xdg");
    std::fs::create_dir(&home).unwrap();
    std::fs::create_dir(&xdg).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rup")).with_file_name("rupd");
    let socket = dir.path().join("rupd.sock");
    let mut command = Command::new(rupd);
    daemon::rupd_harness::isolate(
        &mut command,
        dir.path(),
        &home,
        std::env::vars_os().map(|(name, _)| name),
    );
    let mut daemon = Refused {
        child: command
            .arg(dir.path())
            .arg("--attached")
            .env("RUPD_SOCKET", &socket)
            .env_remove("ROUNDUP_DATA_DIR")
            .env("HOME", &home)
            .env("XDG_DATA_HOME", &xdg)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    };
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Ok(client) = rpc::Client::connect(&socket).await
                && client.request("daemon.ping", ()).await.is_ok()
            {
                break;
            }
            assert!(daemon.child.try_wait().unwrap().is_none());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("fallback Daemon answered daemon.ping");
    let root = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/dev.roundup.app")
    } else {
        xdg.join("dev.roundup.app")
    };
    let data = rupd::data::project_data(&root, dir.path()).unwrap();
    assert!(data.join("project.db").is_file());
    let pid = daemon.child.id();
    drop(daemon);
    assert_reaped(pid);
    drop(run);
    assert!(!path.exists());
}

async fn worktree_of(client: &rpc::Client, id: &str) -> PathBuf {
    let tree = rail_tree(client).await;
    let node = tree.iter().find(|node| node.id == id).unwrap();
    PathBuf::from(node.worktree().unwrap().path)
}

async fn worktrees_on(project: &Project) {
    project
        .client()
        .await
        .request("project.setWorktrees", json!({"on": true, "check": "true"}))
        .await
        .unwrap();
}

fn same_named() -> tempfile::TempDir {
    let parent = tempfile::tempdir().unwrap();
    let dir = tempfile::Builder::new()
        .prefix("same")
        .rand_bytes(0)
        .tempdir_in(parent.path())
        .unwrap();
    git(dir.path(), &["init", "-q"]);
    std::fs::write(dir.path().join("README.md"), "hello\n").unwrap();
    git(dir.path(), &["add", "-A"]);
    git(
        dir.path(),
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-q",
            "-m",
            "first",
        ],
    );
    std::mem::forget(parent);
    dir
}

fn short_hash(project: &Path) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(
        project
            .canonicalize()
            .unwrap()
            .as_os_str()
            .as_encoded_bytes(),
    );
    digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[tokio::test]
async fn wl8772a_a_new_worktree_lives_outside_its_project_folder() {
    let mut parents = Vec::new();
    for _ in 0..2 {
        let dir = same_named();
        let data = tempfile::tempdir().unwrap();
        daemon::keep_no_spares(data.path(), dir.path());
        let project = open(dir, data);
        worktrees_on(&project).await;
        let client = project.client().await;
        let node = project.spawn_agent(&client).await;
        let path = worktree_of(&client, &node.base.id).await;
        let expected = project
            .data
            .path()
            .join("worktrees")
            .join(format!("same-{}", short_hash(project.dir.path())))
            .join(format!("agent-{}", node.base.id));
        assert_eq!(
            path.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
        assert!(!path.starts_with(project.dir.path().canonicalize().unwrap()));
        assert!(!project.dir.path().join(".roundup").exists());
        let exclude = std::fs::read_to_string(project.dir.path().join(".git/info/exclude"))
            .unwrap_or_default();
        assert!(!exclude.contains(".roundup"));
        parents.push(short_hash(project.dir.path()));
    }
    assert_ne!(parents[0], parents[1]);
}

#[tokio::test]
async fn wl8772b_a_worktrees_writes_never_reach_the_project_folder() {
    let dir = repository();
    let project = open(dir, tempfile::tempdir().unwrap());
    worktrees_on(&project).await;
    let client = project.client().await;
    let node = project.spawn_agent(&client).await;
    let before = listing(project.dir.path());

    let worktree = worktree_of(&client, &node.base.id).await;
    std::fs::create_dir_all(worktree.join("target/debug")).unwrap();
    std::fs::write(worktree.join("target/debug/out"), "built").unwrap();
    std::fs::write(worktree.join("notes.txt"), "x").unwrap();

    let outside_git = |paths: BTreeSet<PathBuf>| -> BTreeSet<PathBuf> {
        paths
            .into_iter()
            .filter(|path| !path.starts_with(".git"))
            .collect()
    };
    assert_eq!(
        outside_git(listing(project.dir.path())),
        outside_git(before)
    );
    assert_eq!(git(project.dir.path(), &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn wl8772c_the_agent_starts_with_its_folder_trusted() {
    let dir = repository();
    let project = open(dir, tempfile::tempdir().unwrap());
    worktrees_on(&project).await;
    let client = project.client().await;
    let node = project.spawn_agent(&client).await;
    let worktree = worktree_of(&client, &node.base.id).await;

    let config = project.data.path().join("claude-config/.claude.json");
    let config: Value = serde_json::from_slice(&std::fs::read(config).unwrap()).unwrap();
    let trusted = config["projects"]
        .as_object()
        .unwrap()
        .iter()
        .any(|(path, entry)| {
            entry["hasTrustDialogAccepted"] == true
                && worktree
                    .canonicalize()
                    .unwrap()
                    .starts_with(Path::new(path).canonicalize().unwrap())
        });
    assert!(trusted, "{config}");
}

#[tokio::test]
async fn wl8772d_existing_worktrees_stay_where_they_are() {
    let dir = repository();
    let mut project = open(dir, tempfile::tempdir().unwrap());
    worktrees_on(&project).await;
    let client = project.client().await;
    let node = project.spawn_agent(&client).await;
    let new = worktree_of(&client, &node.base.id).await;
    let old = project.dir.path().join(".roundup/worktrees/agent-old");
    git(
        project.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "roundup/agent-old",
            old.to_str().unwrap(),
        ],
    );
    std::fs::write(old.join("kept.txt"), "kept").unwrap();

    let env = env_for(project.data.path());
    let pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    project.restart(&pairs);

    let client = project.client().await;
    let again = project.spawn_agent(&client).await;
    assert_eq!(worktree_of(&client, &node.base.id).await, new);
    assert_eq!(
        std::fs::read_to_string(old.join("kept.txt")).unwrap(),
        "kept"
    );
    let fresh = worktree_of(&client, &again.base.id).await;
    assert!(!fresh.starts_with(project.dir.path().canonicalize().unwrap()));
    assert!(fresh.starts_with(project.data.path().canonicalize().unwrap()));
}

fn project_data_folder(data: &Path, project: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};
    let canonical = project.canonicalize().unwrap();
    let hex: String = Sha256::digest(canonical.as_os_str().as_encoded_bytes())
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let name = canonical
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    data.join("projects").join(format!("{name}-{hex}"))
}

fn ready_spares(data: &Path) -> usize {
    glob_ready(&data.join("worktrees"))
}

fn glob_ready(root: &Path) -> usize {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|parent| std::fs::read_dir(parent.path()).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "ready"))
        .count()
}

#[tokio::test]
async fn n2_wl8847e_spares_leave_the_project_folder_as_it_was() {
    let dir = repository();
    let data = tempfile::tempdir().unwrap();
    let settings = project_data_folder(data.path(), dir.path());
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(settings.join("spare.json"), r#"{"count": 1}"#).unwrap();
    let exclude = dir.path().join(".git/info/exclude");
    let (list, status, excluded) = (
        listing(dir.path()),
        git(dir.path(), &["status", "--porcelain"]),
        std::fs::read(&exclude).ok(),
    );
    let outside_git = |paths: BTreeSet<PathBuf>| -> BTreeSet<PathBuf> {
        paths
            .into_iter()
            .filter(|path| !path.starts_with(".git"))
            .collect()
    };
    let data_path = data.path().to_owned();
    let project = open(dir, data);
    worktrees_on(&project).await;
    daemon::poll_until("a ready spare", async || {
        (ready_spares(&data_path) >= 1).then_some(())
    })
    .await;

    let client = project.client().await;
    let node = project.spawn_agent(&client).await;
    let worktree = worktree_of(&client, &node.base.id).await;

    assert!(worktree.starts_with(data_path.join("worktrees")));
    assert!(
        worktree
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("spare-")
    );
    let root = project.dir.path();
    assert_eq!(outside_git(listing(root)), outside_git(list));
    assert_eq!(git(root, &["status", "--porcelain"]), status);
    assert!(!root.join(".roundup").exists());
    assert_eq!(std::fs::read(&exclude).ok(), excluded);
}
