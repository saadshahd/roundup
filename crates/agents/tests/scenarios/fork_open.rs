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
        let (folder, mut f, ws, child, sibling, attempt) = removed_finished_child().await;
        while f.events.try_recv().is_ok() {}
        match path {
            "status write" => {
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

mod update_keeps_runs {
    use super::{CONVERSATION, json};
    use crate::common::{Fixture, status_of};
    use contracts::Kind;
    use rpc::Module;

    const LAUNCHES: &str = "echo started >> \"$(dirname \"$0\")/launches.log\"\nexec sleep 30";

    async fn ack(f: &Fixture, id: &str, source: &str) {
        let attempt = f.attempt(id).await;
        f.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": {
                "hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": source}}),
        )
        .await
        .unwrap();
    }

    async fn resumed(f: &Fixture, method: &str, id: &str) {
        f.call("agent.stop", json!({"id": id})).await.unwrap();
        let before = f.attempt(id).await;
        let resuming = f.call(method, json!({"id": id}));
        let acking = async {
            f.until_attempt_changed(id, &before).await;
            ack(f, id, "resume").await;
        };
        let (resumed, ()) = tokio::join!(resuming, acking);
        resumed.unwrap();
    }

    async fn running_pair() -> (Fixture, String, String) {
        let f = Fixture::running(LAUNCHES);
        let ws = f.workstream("ws", None).await;
        f.call("rail.startDoor", json!({"id": ws})).await.unwrap();
        ack(&f, &ws, "startup").await;
        launched(&f, 1).await;
        let agent = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &agent, "startup").await;
        launched(&f, 2).await;
        resumed(&f, "rail.startDoor", &ws).await;
        launched(&f, 3).await;
        resumed(&f, "agent.resume", &agent).await;
        launched(&f, 4).await;
        (f, ws, agent)
    }

    async fn launched(f: &Fixture, n: usize) {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(10));
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while launches(f) < n {
                tick.tick().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("launch line {n} logs in time"));
    }

    fn record(f: &Fixture, id: &str) -> serde_json::Value {
        let body = std::fs::read(f.dir.path().join("owners").join(format!("{id}.json"))).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    async fn pid(f: &Fixture, id: &str) -> u32 {
        let tree = f.tree().await;
        let terminal = tree.iter().find(|n| n.id == id).unwrap().terminal_id();
        f.terminals
            .program_pid(&terminal.expect("a Terminal"))
            .expect("a program")
    }

    fn alive(pid: u32) -> bool {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .unwrap()
            .success()
    }

    fn launches(f: &Fixture) -> usize {
        std::fs::read_to_string(f.dir.path().join("launches.log"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    #[tokio::test]
    async fn ukr1_a_resumed_door_and_a_resumed_agent_save_their_owner_record() {
        let (f, ws, agent) = running_pair().await;

        for id in [&ws, &agent] {
            assert_eq!(
                record(&f, id)["attempt"].as_str().unwrap(),
                f.attempt(id).await,
                "{id}'s record names its current Attempt"
            );
        }
    }

    #[tokio::test]
    async fn ukr2_reopen_reattaches_a_door_and_a_resumed_agent_on_the_same_terminal_and_attempt() {
        let (f, ws, agent) = running_pair().await;
        let (door_pid, agent_pid) = (pid(&f, &ws).await, pid(&f, &agent).await);
        let (door_attempt, agent_attempt) = (f.attempt(&ws).await, f.attempt(&agent).await);
        let launched = launches(&f);

        let f = f.reopen_over_core();
        let mut kept = f.agents.reattach_owners().await;
        kept.sort();

        let mut both = vec![ws.clone(), agent.clone()];
        both.sort();
        assert_eq!(kept, both);
        let tree = f.tree().await;
        for (id, pid_before, attempt) in [
            (&ws, door_pid, door_attempt),
            (&agent, agent_pid, agent_attempt),
        ] {
            assert_ne!(
                status_of(&tree, id).kind,
                Kind::Done,
                "{id} reports running"
            );
            assert_eq!(f.attempt(id).await, attempt);
            assert_eq!(pid(&f, id).await, pid_before, "{id} keeps its program");
        }
        assert_eq!(launches(&f), launched, "nothing new launches");
    }

    #[tokio::test]
    async fn ukr3_a_start_after_reopen_leaves_the_live_program_alive() {
        let (f, ws, agent) = running_pair().await;
        let (door_pid, agent_pid) = (pid(&f, &ws).await, pid(&f, &agent).await);
        std::fs::remove_file(f.dir.path().join("owners").join(format!("{agent}.json"))).unwrap();

        let f = f.reopen_over_core();
        f.agents.reattach_owners().await;
        let _ = f.call("rail.startDoor", json!({"id": ws})).await;
        let _ = f.call("agent.resume", json!({"id": agent})).await;

        assert!(alive(door_pid), "the Door's program is alive");
        assert!(alive(agent_pid), "the Agent's program is alive");
    }

    #[tokio::test]
    async fn ukr4_reattach_keeps_the_channel_state_and_arms_no_deadline() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &id, "startup").await;
        let mut ctx = f.ctx();
        ctx.actor = contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: id.clone(),
            parent: None,
        };
        f.agents
            .call(&ctx, "agent.channelUp", json!({"id": id}))
            .await
            .unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

        let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.channel(), Some(contracts::agent::Channel::Up));
    }

    #[tokio::test]
    async fn ukr4a_a_channel_unread_at_the_exit_settles_after_the_reattach() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &id, "startup").await;
        let recorded = record(&f, &id);
        assert_eq!(recorded["status"]["kind"], "idle");
        assert_eq!(recorded["channel"], serde_json::Value::Null);

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

        tokio::time::pause();
        tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        f.core_turn(&id).await;

        let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.channel(), Some(contracts::agent::Channel::Missing));
    }

    #[tokio::test]
    async fn a8473k_a_signal_before_the_owner_record_survives_a_reopen() {
        let (f, _ws, agent) = running_pair().await;
        let tree = f.tree().await;
        assert_eq!(
            status_of(&tree, &agent).kind,
            Kind::Idle,
            "the resumed Agent is quiet"
        );
        assert_eq!(
            record(&f, &agent)["status"]["kind"],
            "idle",
            "the record starts from the live run's Status"
        );

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await.len(), 2);

        let tree = f.tree().await;
        assert_eq!(status_of(&tree, &agent).kind, Kind::Idle);
    }

    #[tokio::test]
    async fn a8473k_a_reattached_quiet_run_resolves_to_idle() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &id, "startup").await;
        let path = f.dir.path().join("owners").join(format!("{id}.json"));
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        stored["status"] = serde_json::Value::Null;
        stored["channel"] = serde_json::Value::Null;
        std::fs::write(&path, stored.to_string()).unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);
        let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.channel(), Some(contracts::agent::Channel::Pending));

        tokio::time::pause();
        tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        f.core_turn(&id).await;

        let tree = f.tree().await;
        assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
        let node = tree.iter().find(|n| n.id == id).unwrap();
        assert_eq!(node.channel(), Some(contracts::agent::Channel::Missing));
    }

    #[tokio::test]
    async fn ae11666d_owner_file_left_stale_is_repaired_at_start() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &id, "startup").await;
        let uninterrupted = record(&f, &id);
        let path = f.dir.path().join("owners").join(format!("{id}.json"));
        let mut stale = uninterrupted.clone();
        stale["status"] = serde_json::Value::Null;
        stale["channel"] = serde_json::Value::Null;
        std::fs::write(&path, stale.to_string()).unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

        let repaired = record(&f, &id);
        assert_eq!(repaired["attempt"], uninterrupted["attempt"]);
        assert_eq!(repaired["core_id"], uninterrupted["core_id"]);
        assert_eq!(repaired["input_started"], uninterrupted["input_started"]);

        tokio::time::pause();
        tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        f.core_turn(&id).await;

        assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    }

    #[tokio::test]
    async fn ukr6_a_terminal_with_no_owner_record_keeps_its_inbox_over_a_reopen() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        let before = record(&f, &id);
        std::fs::remove_file(f.dir.path().join("owners").join(format!("{id}.json"))).unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

        let after = record(&f, &id);
        assert_eq!(after["core_id"], before["core_id"]);
        assert_eq!(after["inbox"], before["inbox"]);
    }

    #[tokio::test]
    async fn ukr7_a_first_order_in_the_launch_is_matched_after_a_reopen() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, Some("build it")).await.unwrap().base.id;
        let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
        db.execute("UPDATE nodes SET engine = 'opencode' WHERE id = ?1", [&id])
            .unwrap();
        let state = async |f: &Fixture| {
            let read = f.call("agent.instructions", json!({"id": id})).await;
            read.unwrap()["deliveries"][0]["state"].clone()
        };

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);
        assert_eq!(state(&f).await, "prepared");

        db.execute_batch(
            "CREATE TRIGGER busy BEFORE UPDATE ON instruction_deliveries
             BEGIN SELECT RAISE(ABORT, 'database is locked'); END",
        )
        .unwrap();
        let unread =
            json!({"id": id, "attempt": "1", "payload": {"hook_event_name": "PreToolUse"}});
        f.call("agent.signal", unread).await.unwrap_err();
        assert_eq!(state(&f).await, "prepared");
        db.execute_batch("DROP TRIGGER busy").unwrap();

        ack(&f, &id, "startup").await;
        assert_eq!(state(&f).await, "submitted");
    }

    #[tokio::test]
    async fn a8473l_a_saved_starting_status_resolves_to_idle_on_reattach() {
        let f = Fixture::running(LAUNCHES);
        let id = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &id, "startup").await;
        let path = f.dir.path().join("owners").join(format!("{id}.json"));
        let mut stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        stored["status"]["kind"] = "working".into();
        stored["status"]["label"] = "starting".into();
        stored["channel"] = serde_json::Value::Null;
        std::fs::write(&path, stored.to_string()).unwrap();

        let f = f.reopen_over_core();
        assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

        tokio::time::pause();
        tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        f.core_turn(&id).await;

        let tree = f.tree().await;
        assert_eq!(status_of(&tree, &id).kind, Kind::Idle);
        let node = tree.iter().find(|n| n.id == id).unwrap();
        assert_ne!(node.channel(), Some(contracts::agent::Channel::Pending));
    }

    #[tokio::test]
    async fn ap12_a_reopen_shows_error_for_an_agent_that_can_never_be_resumed() {
        let f = Fixture::running(LAUNCHES);
        let resumable = f.spawn(None, None).await.unwrap().base.id;
        ack(&f, &resumable, "startup").await;
        let never = f.spawn(None, None).await.unwrap().base.id;
        let cut = f.spawn(None, None).await.unwrap().base.id;
        for id in [&resumable, &never, &cut] {
            let tree = f.tree().await;
            let terminal = tree.iter().find(|n| n.id == *id).unwrap().terminal_id();
            f.terminals.kill(&terminal.unwrap()).await.unwrap();
        }
        rusqlite::Connection::open(f.dir.path().join("agents.db"))
            .unwrap()
            .execute("UPDATE nodes SET attempt = 0 WHERE id = ?1", [&cut])
            .unwrap();

        let f = f.reopen_over_core();
        assert!(f.agents.reattach_owners().await.is_empty());

        let tree = f.tree().await;
        assert_eq!(status_of(&tree, &resumable).kind, Kind::Done);
        assert_eq!(status_of(&tree, &never).kind, Kind::Error);
        assert_eq!(status_of(&tree, &cut).kind, Kind::Error, "no Attempt began");
        f.call("agent.resume", json!({"id": never}))
            .await
            .unwrap_err();
    }
}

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
