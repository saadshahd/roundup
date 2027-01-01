use std::path::{Path, PathBuf};
use std::process::Command;

use contracts::Kind;
use rpc::{Bus, code};
use serde_json::json;

use crate::common::{Fixture, fake_claude, init_repo, status_of};

const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";

struct Folder {
    root: tempfile::TempDir,
    data: PathBuf,
    bin: String,
    log: PathBuf,
}

impl Folder {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("projects").join("key");
        std::fs::create_dir_all(&data).unwrap();
        let log = root.path().join("argv.log");
        let bin = fake_claude(
            root.path(),
            &format!("echo \"$@\" >> '{}'\nexec sleep 30", log.display()),
        );
        Self {
            root,
            data,
            bin,
            log,
        }
    }

    fn open(&self) -> Fixture {
        folder_in_project(self, self.root.path())
    }

    async fn live_agent(&self) -> (String, String) {
        let f = self.open();
        let node = spawn_in(&f, self.root.path()).await.unwrap();
        let attempt = f.attempt(&node.id).await;
        f.call(
            "agent.signal",
            json!({"id": node.id, "attempt": attempt, "payload": {
                "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "startup"}}),
        )
        .await
        .unwrap();
        crate::common::save_transcript_in(&self.data, "-fixture", CONVERSATION);
        crate::common::until_file(&self.log).await;
        let ws = f.workstream("ws", None).await;
        f.call("workstream.setAuto", json!({"id": ws, "auto": true}))
            .await
            .unwrap();
        (node.base.id, ws)
    }

    fn mark_fork(&self) {
        std::fs::write(self.root.path().join("fork.json"), "{}").unwrap();
    }

    fn launches(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[tokio::test]
async fn fop5978a_fork_opens_every_agent_stopped() {
    let folder = Folder::new();
    let (id, _) = folder.live_agent().await;
    let launched = folder.launches().len();
    folder.mark_fork();

    let f = folder.open();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;

    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert_eq!(status_of(&tree, &id).kind, Kind::Done);
    assert!(node.can_resume() && node.terminal_id().is_none());
    assert_eq!(folder.launches().len(), launched, "no program starts");
    assert!(f.terminals.list().await.is_empty());
}

#[tokio::test]
async fn fop5978a_live_folder_opens_unchanged() {
    let folder = Folder::new();
    let (_, ws) = folder.live_agent().await;

    let f = folder.open();

    let tree = f.tree().await;
    assert!(tree.iter().find(|n| n.id == ws).unwrap().auto());
}

#[tokio::test]
async fn fop5978b_fork_turns_auto_off() {
    let folder = Folder::new();
    let (_, ws) = folder.live_agent().await;
    folder.mark_fork();

    let f = folder.open();

    assert!(!f.tree().await.iter().find(|n| n.id == ws).unwrap().auto());
    f.call("workstream.setAuto", json!({"id": ws, "auto": true}))
        .await
        .unwrap();
    assert!(f.tree().await.iter().find(|n| n.id == ws).unwrap().auto());
}

fn copied_owner(folder: &Folder, name: &str) -> PathBuf {
    let owners = folder.data.join("owners");
    std::fs::create_dir_all(&owners).unwrap();
    let record = owners.join(format!("{name}.json"));
    std::fs::write(
        &record,
        json!({
            "attempt": "1",
            "core_id": name,
            "cwd": "/tmp",
            "cols": 80,
            "rows": 24,
            "program": "claude",
            "socket": format!("/tmp/{name}.sock"),
        })
        .to_string(),
    )
    .unwrap();
    record
}

#[tokio::test]
async fn fop10003g_first_open_clears_copied_owner_records() {
    let folder = Folder::new();
    let record = copied_owner(&folder, "live");
    folder.mark_fork();

    let f = folder.open();

    assert!(!record.exists());
    assert!(f.agents.retained_sockets().is_empty());
}

#[tokio::test]
async fn fop10003g_later_opens_keep_the_forks_own_records() {
    let folder = Folder::new();
    copied_owner(&folder, "live");
    folder.mark_fork();
    drop(folder.open());
    let own = copied_owner(&folder, "own");

    let f = folder.open();

    assert!(own.exists());
    assert_eq!(f.agents.retained_sockets().len(), 1);
}

#[tokio::test]
async fn fop10003g_live_folder_keeps_its_owner_records() {
    let folder = Folder::new();
    let record = copied_owner(&folder, "live");

    let f = folder.open();

    assert!(record.exists());
    assert_eq!(f.agents.retained_sockets().len(), 1);
}

async fn resumed_argv(folder: &Folder) -> String {
    let f = std::sync::Arc::new(folder.open());
    let tree = f.tree().await;
    let id = tree
        .iter()
        .find(|n| n.kind() == contracts::agent::NodeKind::Agent)
        .unwrap()
        .id
        .clone();
    std::fs::write(&folder.log, "").unwrap();
    let resuming = tokio::spawn({
        let f = std::sync::Arc::clone(&f);
        async move { f.call("agent.resume", json!({"id": id})).await }
    });
    let line = crate::common::until_file(&folder.log).await;
    resuming.abort();
    line.trim_end().to_owned()
}

#[tokio::test]
async fn fop5978c_resume_in_a_fork_passes_fork_session() {
    let folder = Folder::new();
    folder.live_agent().await;
    folder.mark_fork();

    let argv = resumed_argv(&folder).await;

    assert!(argv.contains(&format!("--resume {CONVERSATION}")), "{argv}");
    assert!(argv.contains("--fork-session"), "{argv}");
}

#[tokio::test]
async fn fop5978c_resume_of_a_fork_own_agent_does_not() {
    let folder = Folder::new();
    folder.mark_fork();
    let f = std::sync::Arc::new(folder.open());
    let node = spawn_in(&f, folder.root.path()).await.unwrap();
    let attempt = f.attempt(&node.id).await;
    f.call(
        "agent.signal",
        json!({"id": node.id, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "startup"}}),
    )
    .await
    .unwrap();
    crate::common::save_transcript_in(&folder.data, "-fixture", CONVERSATION);
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    std::fs::write(&folder.log, "").unwrap();
    let id = node.id.clone();
    let resuming = tokio::spawn({
        let f = std::sync::Arc::clone(&f);
        async move { f.call("agent.resume", json!({"id": id})).await }
    });
    let line = crate::common::until_file(&folder.log).await;
    resuming.abort();

    assert!(line.contains(&format!("--resume {CONVERSATION}")), "{line}");
    assert!(!line.contains("--fork-session"), "{line}");
}

#[tokio::test]
async fn fop5978b_a_second_open_keeps_a_fork_agents_auto() {
    let folder = Folder::new();
    folder.live_agent().await;
    folder.mark_fork();
    let first = folder.open();
    let own = first.workstream("own", None).await;
    first
        .call("workstream.setAuto", json!({"id": own, "auto": true}))
        .await
        .unwrap();
    drop(first);

    let second = folder.open();

    assert!(
        second
            .tree()
            .await
            .iter()
            .find(|n| n.id == own)
            .unwrap()
            .auto()
    );
}

#[tokio::test]
async fn fop5978b_a_second_open_turns_a_brought_agent_auto_off() {
    let folder = Folder::new();
    let (_, ws) = folder.live_agent().await;
    folder.mark_fork();
    let first = folder.open();
    first
        .call("workstream.setAuto", json!({"id": ws, "auto": true}))
        .await
        .unwrap();
    drop(first);

    let second = folder.open();

    assert!(
        !second
            .tree()
            .await
            .iter()
            .find(|n| n.id == ws)
            .unwrap()
            .auto()
    );
}

#[tokio::test]
async fn fop5978c_resume_in_a_live_folder_does_not() {
    let folder = Folder::new();
    folder.live_agent().await;

    let argv = resumed_argv(&folder).await;

    assert!(argv.contains(&format!("--resume {CONVERSATION}")), "{argv}");
    assert!(!argv.contains("--fork-session"), "{argv}");
}

fn git(project: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(project)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn snapshot(project: &Path) -> (String, String) {
    (
        git(project, &["worktree", "list", "--porcelain"]),
        git(project, &["for-each-ref"]),
    )
}

fn fork_over(project: &Path) -> (Folder, PathBuf) {
    let folder = Folder::new();
    init_repo(project);
    let tree = folder.root.path().join("wt");
    git(
        project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "agent",
            tree.to_str().unwrap(),
        ],
    );
    (folder, tree)
}

async fn brought_agent_in_a_live_worktree() -> (tempfile::TempDir, Folder, Fixture, PathBuf, String)
{
    let project = tempfile::tempdir().unwrap();
    let (folder, tree) = fork_over(project.path());
    let live = folder_in_project(&folder, project.path());
    let id = spawn_in(&live, project.path()).await.unwrap().base.id;
    live.call("agent.stop", json!({"id": id})).await.unwrap();
    drop(live);
    let db = rusqlite::Connection::open(folder.data.join("agents.db")).unwrap();
    db.execute(
        "UPDATE nodes SET worktree_path=?1, worktree_branch='agent', worktree_base='main',
         conversation_id=?2, conversation_cwd=?3",
        [
            tree.to_str().unwrap(),
            CONVERSATION,
            project.path().to_str().unwrap(),
        ],
    )
    .unwrap();
    crate::common::save_transcript_in(&folder.data, "-fixture", CONVERSATION);
    folder.mark_fork();
    let f = folder_in_project(&folder, project.path());
    (project, folder, f, tree, id)
}

#[tokio::test]
async fn fop5978d_fork_never_provisions_in_the_live_project() {
    let (project, folder, f, _, id) = brought_agent_in_a_live_worktree().await;
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let before = snapshot(project.path());
    let launched = folder.launches().len();

    let resumed = f.call("agent.resume", json!({"id": id})).await;

    assert_eq!(resumed.unwrap_err().code, code::INVALID_PARAMS);
    assert_eq!(snapshot(project.path()), before);
    assert_eq!(folder.launches().len(), launched);
}

#[tokio::test]
async fn fop5978d_fork_never_removes_a_live_worktree() {
    let (project, _folder, f, tree, id) = brought_agent_in_a_live_worktree().await;
    let before = snapshot(project.path());

    f.call("rail.remove", json!({"id": id})).await.unwrap();

    assert_eq!(snapshot(project.path()), before);
    assert!(tree.is_dir());
}

#[tokio::test]
async fn fop5978d_a_fork_own_agent_gets_a_worktree() {
    let project = tempfile::tempdir().unwrap();
    let (folder, _) = fork_over(project.path());
    folder.mark_fork();
    let f = folder_in_project(&folder, project.path());
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();

    let node = spawn_in(&f, project.path()).await.unwrap();

    assert!(node.worktree().is_some_and(|w| Path::new(&w.path).is_dir()));
}

#[tokio::test]
async fn fop5978f_a_forked_removal_leaves_the_row_removed() {
    let (_project, _folder, f, tree, id) = brought_agent_in_a_live_worktree().await;

    f.call("rail.remove", json!({"id": id})).await.unwrap();

    let rows = f.call("rail.tree", json!(null)).await.unwrap();
    assert!(rows.as_array().unwrap().iter().all(|row| row["id"] != id));
    assert!(tree.is_dir());
}

async fn removed_finished_child() -> (Folder, Fixture, String, String, String, String) {
    let folder = Folder::new();
    let f = folder.open();
    let ws = f.workstream("team", None).await;
    f.call("rail.startDoor", json!({"id": ws})).await.unwrap();
    let child = spawn_under(&f, folder.root.path(), &ws).await;
    let sibling = spawn_under(&f, folder.root.path(), &ws).await;
    let attempt = f.attempt(&child).await;
    f.call(
        "agent.signal",
        json!({"id": child, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "startup"}}),
    )
    .await
    .unwrap();
    crate::common::save_transcript_in(&folder.data, "-fixture", CONVERSATION);
    f.call("agent.stop", json!({"id": child})).await.unwrap();
    f.until(|t| status_of(t, &child).kind == Kind::Done).await;
    f.call("rail.remove", json!({"id": child})).await.unwrap();
    (folder, f, ws, child, sibling, attempt)
}

#[tokio::test]
async fn rrr9952a_a_removed_finished_child_stays_removed() {
    for path in [
        "status write",
        "settlement note",
        "digest",
        "wake",
        "door refresh",
        "terminal refresh",
        "helper refresh",
        "resume",
        "sibling move",
    ] {
        late_event_leaves_no_row(path).await;
    }
}

#[tokio::test]
async fn rsr1c_a_late_event_of_a_removed_agent_inserts_no_row() {
    for path in ["hook", "message", "wake", "resume", "sibling move"] {
        late_event_leaves_no_row(path).await;
    }
}

async fn late_event_leaves_no_row(path: &str) {
    {
        let (folder, mut f, ws, child, sibling, attempt) = removed_finished_child().await;
        while f.events.try_recv().is_ok() {}
        match path {
            "status write" | "hook" => {
                let ended = f
                    .call(
                        "agent.signal",
                        json!({"id": child, "attempt": attempt, "payload": {"hook_event_name": "Stop"}}),
                    )
                    .await;
                assert!(ended.is_err(), "{path}");
            }
            "settlement note" => {
                f.call("agent.stop", json!({"id": ws})).await.unwrap();
                f.until(|t| status_of(t, &ws).kind == Kind::Done).await;
            }
            "message" => {
                let _ = f
                    .call(
                        "message.send",
                        json!({"to": child, "kind": "note", "body": "late"}),
                    )
                    .await;
            }
            "digest" => {
                let _ = f.call("agent.digest", json!({"id": ws})).await;
            }
            "wake" => {
                let _ = f
                    .call("agent.wake", json!({"ids": [child], "within": 1}))
                    .await;
            }
            "door refresh" => {
                let _ = f.call("rail.startDoor", json!({"id": ws})).await;
            }
            "terminal refresh" => {
                let cwd = folder.root.path().to_string_lossy().into_owned();
                let _ = f.call("terminal.spawn", json!({"cwd": cwd})).await;
                let _ = f.call("terminal.list", json!(null)).await;
            }
            "helper refresh" => {
                let _ = f
                    .call("rail.rename", json!({"id": ws, "name": "team"}))
                    .await;
            }
            "resume" => {
                let resumed = f.call("agent.resume", json!({"id": child})).await;
                assert!(resumed.is_err(), "{path}");
            }
            _ => {
                f.call(
                    "rail.move",
                    json!({"id": sibling, "parent": ws, "index": 0}),
                )
                .await
                .unwrap();
            }
        }
        let quiet = std::time::Duration::from_millis(300);
        while let Ok(Ok(event)) = tokio::time::timeout(quiet, f.events.recv()).await {
            match event.data {
                contracts::EventData::AgentStatus(status) => {
                    assert_ne!(status.id, child, "{path} named the removed row");
                }
                contracts::EventData::RailNodesChanged(nodes) => {
                    assert!(
                        nodes.iter().all(|n| n.id != child),
                        "{path} sent the removed row in rail.nodesChanged"
                    );
                }
                _ => {}
            }
        }
        assert!(
            f.tree().await.iter().all(|n| n.id != child),
            "{path} re-inserted the row"
        );
    }
}

async fn spawn_under(f: &Fixture, project: &Path, parent: &str) -> String {
    let cwd = project.to_string_lossy().into_owned();
    let node = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": parent}),
        )
        .await
        .unwrap();
    node["id"].as_str().unwrap().to_owned()
}

fn folder_in_project(folder: &Folder, project: &Path) -> Fixture {
    let bus = Bus::new();
    let terminals =
        std::sync::Arc::new(terminal::Terminals::open(&folder.data, bus.clone()).unwrap());
    folder_over(folder, project, bus, terminals)
}

fn folder_over(
    folder: &Folder,
    project: &Path,
    bus: Bus,
    terminals: std::sync::Arc<terminal::Terminals>,
) -> Fixture {
    let events = bus.subscribe();
    let rup = folder.root.path().join("rup");
    std::fs::write(&rup, "").unwrap();
    let launcher =
        agents::claude_code::Launcher::new(&folder.bin, folder.data.join("claude.json"), rup, None);
    let agents = agents::Agents::open_in(
        project,
        &folder.data,
        bus.clone(),
        std::sync::Arc::clone(&terminals),
        launcher,
        agents::worktree::Git::from_env(),
        agents::Quiet::default().shared(),
    )
    .unwrap();
    Fixture {
        dir: tempfile::tempdir().unwrap(),
        bus,
        events,
        agents,
        terminals,
    }
}

async fn spawn_in(
    f: &Fixture,
    project: &Path,
) -> Result<contracts::agent::RailNode, rpc::RpcError> {
    let cwd = project.to_string_lossy().into_owned();
    let node = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": null}),
        )
        .await?;
    Ok(serde_json::from_value(node).unwrap())
}

#[tokio::test]
async fn mc52_daemon_open_ends_a_core_terminal_of_no_agent_with_no_owner_records() {
    let f = Fixture::new();
    let project = f
        .dir
        .path()
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    f.terminals
        .spawn_labelled(
            contracts::terminal::SpawnParams {
                cwd: project.clone(),
                command: Some(vec!["cat".into()]),
                env: Default::default(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            },
            terminal::reconcile::labels(&project, "no-such-agent", "1", None, None),
        )
        .await
        .unwrap();

    assert!(f.agents.reattach_owners().await.is_empty());

    let (left, _) = f.terminals.reconcile_open(&project, &[]).await.unwrap();
    assert!(
        left.is_empty(),
        "open left a Terminal of no Agent: {left:?}"
    );
}

mod update_keeps_runs;

async fn signal_start(f: &Fixture, id: &str) {
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "startup"}}),
    )
    .await
    .unwrap();
}

async fn running_then_reopened_over_its_core(
    folder: &Folder,
    fork_first: bool,
) -> (String, Fixture) {
    if fork_first {
        folder.mark_fork();
    }
    let first = folder.open();
    first.terminals.keep_programs_across_restarts().unwrap();
    let node = spawn_in(&first, folder.root.path()).await.unwrap();
    signal_start(&first, &node.id).await;
    crate::common::save_transcript_in(&folder.data, "-fixture", CONVERSATION);
    crate::common::until_file(&folder.log).await;
    let Fixture {
        bus,
        agents,
        terminals,
        ..
    } = first;
    drop(agents);
    if !fork_first {
        std::fs::remove_dir_all(folder.data.join("owners")).ok();
        folder.mark_fork();
    }
    let second = folder_over(folder, folder.root.path(), bus, terminals);
    (node.id.clone(), second)
}

#[tokio::test]
async fn fop5978g_a_fork_does_not_attach_the_live_apps_program() {
    let folder = Folder::new();
    let (id, f) = running_then_reopened_over_its_core(&folder, false).await;
    let live = folder.launches().len();
    let f = std::sync::Arc::new(f);

    let resuming = tokio::spawn({
        let f = std::sync::Arc::clone(&f);
        let id = id.clone();
        async move { f.call("agent.resume", json!({"id": id})).await }
    });
    crate::common::until_holds("the Fork launches", || folder.launches().len() > live).await;
    resuming.abort();

    assert_eq!(folder.launches().len(), live + 1);
}

#[tokio::test]
async fn fop5978g_a_fork_attaches_its_own_program() {
    let folder = Folder::new();
    let (id, f) = running_then_reopened_over_its_core(&folder, true).await;
    let launched = folder.launches().len();

    f.call("agent.resume", json!({"id": id})).await.unwrap();

    let tree = f.tree().await;
    assert!(
        tree.iter()
            .find(|n| n.id == id)
            .unwrap()
            .terminal_id()
            .is_some()
    );
    assert_eq!(folder.launches().len(), launched, "no second launch");
}
