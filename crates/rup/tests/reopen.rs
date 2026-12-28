#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "e2e/daemon.rs"]
#[allow(dead_code)]
mod daemon;

use std::time::Duration;

use contracts::agent::RailNode;
use contracts::{EventData, Kind};
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;

use daemon::{rail_tree, wait_until_idle};

#[tokio::test]
async fn u4547e_reparenting_survives_reopen() {
    let logs = tempfile::tempdir().unwrap();
    let launches = logs.path().join("launches");
    let inputs = logs.path().join("inputs");
    let fake = [
        (daemon::CORE_PERSIST, ""),
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
        ("FAKE_CLAUDE_INPUT_LOG", inputs.to_str().unwrap()),
    ];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let workstream: RailNode = serde_json::from_value(
        c.request(
            "rail.createWorkstream",
            json!({"name": "Plan", "parent": null}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    let mode: RailNode = serde_json::from_value(
        c.request(
            "agent.createMode",
            json!({"name": "Review", "prompt": "review it"}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    let mut events = project.subscribed().await;
    let into_workstream = project.spawn_agent(&c).await;
    let mode_agent = project.client().await;
    mode_agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":mode.id,"parent":null}}),
        )
        .await
        .unwrap();
    let into_mode: RailNode = serde_json::from_value(
        mode_agent
            .request(
                "agent.spawn",
                json!({"cwd": project.dir.path(), "name": "Mode child", "engine": "claude-code", "prompt": null, "parent": mode.id, "role": "job"}),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    for (id, parent) in [(&into_workstream.id, &workstream.id)] {
        c.request("rail.move", json!({"id": id, "parent": parent, "index": 0}))
            .await
            .unwrap();
    }
    let ids = [into_workstream.id.clone(), into_mode.id.clone()];
    wait_until_idle(
        &mut events,
        &ids,
        std::time::Instant::now() + Duration::from_secs(30),
    )
    .await
    .unwrap();
    let before = rail_tree(&c).await;
    let original: Vec<contracts::terminal::TerminalInfo> =
        serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap();
    let launched: Vec<Value> = std::fs::read_to_string(&launches)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let mut retained = Vec::new();
    for launch in &launched {
        let argv = launch["argv"].as_array().unwrap();
        let file = |flag| {
            let at = argv.iter().position(|arg| arg == flag).unwrap();
            argv[at + 1].as_str().unwrap()
        };
        let settings: Value =
            serde_json::from_slice(&std::fs::read(file("--settings")).unwrap()).unwrap();
        let mcp: Value =
            serde_json::from_slice(&std::fs::read(file("--mcp-config")).unwrap()).unwrap();
        let config = &mcp["mcpServers"]["roundup"];
        let env: Vec<_> = config["env"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, value)| (key.as_str(), value.as_str().unwrap()))
            .collect();
        let mut child = tokio::process::Command::new(config["command"].as_str().unwrap())
            .args(
                config["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|arg| arg.as_str().unwrap()),
            )
            .env("RUPD_SOCKET", project.socket())
            .envs(env)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        let client = tokio::time::timeout(Duration::from_secs(30), ().serve(transport))
            .await
            .unwrap()
            .unwrap();
        let tools = tokio::time::timeout(Duration::from_secs(30), client.list_all_tools())
            .await
            .unwrap()
            .unwrap();
        retained.push((child, client, settings, tools));
    }
    let old_socket = project.socket().to_owned();
    drop(c);

    let new_socket = logs.path().join("reopened.sock");
    let mut reopened = fake.to_vec();
    reopened.push(("RUPD_SOCKET", new_socket.to_str().unwrap()));
    project.restart(&reopened);
    assert_eq!(project.socket(), new_socket);
    assert_ne!(project.socket(), old_socket);
    let c = project.client().await;
    let after = rail_tree(&c).await;
    let listed: Vec<contracts::terminal::TerminalInfo> =
        serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap();
    assert_eq!(listed.iter().filter(|t| t.running).count(), 2);
    for (id, parent) in [
        (&into_workstream.id, Some(&workstream.id)),
        (&into_mode.id, Some(&mode.id)),
    ] {
        let was = before.iter().find(|n| &n.id == id).unwrap();
        let now = after.iter().find(|n| &n.id == id).expect("same Agent");
        assert_eq!(now.parent.as_ref(), parent);
        assert_eq!(now.name, was.name);
        assert_eq!(now.attempt(), was.attempt(), "same Attempt");
        let was_terminal = original
            .iter()
            .find(|terminal| Some(&terminal.id) == was.terminal_id().as_ref())
            .unwrap();
        let now_terminal = listed
            .iter()
            .find(|terminal| Some(&terminal.id) == now.terminal_id().as_ref())
            .unwrap();
        assert!(now_terminal.running);
        assert_eq!(now_terminal.incarnation, was_terminal.incarnation);
        assert_eq!(
            now_terminal.program_pid, was_terminal.program_pid,
            "same Agent's original program"
        );
        assert_ne!(now.status().map(|s| s.kind), Some(Kind::Done));
        assert!(
            now.terminal_id().is_some(),
            "a Terminal of the new client table"
        );
    }
    for (_child, client, settings, tools) in &retained {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(30), client.list_all_tools())
                .await
                .unwrap()
                .unwrap(),
            *tools,
            "stable vendor tool list"
        );
        let result = tokio::time::timeout(
            Duration::from_secs(30),
            client.call_tool(CallToolRequestParams::new("agent_context")),
        )
        .await
        .unwrap()
        .unwrap();
        assert_ne!(result.is_error, Some(true), "{result:?}");
        let context: contracts::agent::Context =
            serde_json::from_str(&result.content[0].as_text().unwrap().text).unwrap();
        let id = settings["env"]["ROUNDUP_AGENT_ID"].as_str().unwrap();
        assert_eq!(context.this.id, id);
        let node = after.iter().find(|node| node.id == id).unwrap();
        assert_eq!(
            context.parent.as_ref().map(|parent| parent.id.as_str()),
            node.parent.as_deref()
        );
        let mut events = project.subscribed().await;
        let mut hook = tokio::process::Command::new("sh")
            .args([
                "-c",
                settings["hooks"]["PermissionRequest"][0]["hooks"][0]["command"]
                    .as_str()
                    .unwrap(),
            ])
            .env("RUPD_SOCKET", &old_socket)
            .env("RUPQ_DIR", project.dir.path().join("rupq"))
            .envs(
                settings["env"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(key, value)| (key, value.as_str().unwrap())),
            )
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        hook.stdin.take().unwrap().write_all(
            br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
        ).await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_secs(30), hook.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        project
            .next_named("the hook's needs-you", &mut events, |data| match data {
                EventData::AgentStatus(status)
                    if status.id == id && status.status.kind == Kind::NeedsYou =>
                {
                    Some(())
                }
                _ => None,
            })
            .await;
    }
    assert_eq!(
        std::fs::read_to_string(launches).unwrap().lines().count(),
        2
    );
    assert!(!inputs.exists(), "move and reopen type no prompt");
    for (mut child, ..) in retained {
        tokio::time::timeout(Duration::from_secs(5), child.kill())
            .await
            .unwrap()
            .unwrap();
    }
}

#[tokio::test]
async fn a12a_a_reopen_keeps_the_status_and_the_finish_count() {
    let logs = tempfile::tempdir().unwrap();
    let launches = logs.path().join("launches");
    let fake = [
        (daemon::CORE_PERSIST, ""),
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
    ];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let mut events = project.subscribed().await;
    let agent = project.spawn_agent(&c).await;
    wait_until_idle(
        &mut events,
        std::slice::from_ref(&agent.id),
        std::time::Instant::now() + Duration::from_secs(30),
    )
    .await
    .unwrap();
    let before = rail_tree(&c).await;
    let was = before
        .iter()
        .find(|n| n.id == agent.id)
        .unwrap()
        .status()
        .unwrap();
    assert_eq!(was.kind, Kind::Idle);
    drop(c);
    project.restart(&fake);
    let c = project.client().await;
    let mut events = project.subscribed().await;
    let after = rail_tree(&c).await;
    let now = after
        .iter()
        .find(|n| n.id == agent.id)
        .unwrap()
        .status()
        .unwrap();
    assert_eq!(now.kind, Kind::Idle, "first Status is the Run's own");
    assert_eq!(now.finished, was.finished);
    tokio::time::sleep(Duration::from_secs(2)).await;
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(200), events.next_event()).await
    {
        if let EventData::AgentStatus(status) = event.data
            && status.id == agent.id
        {
            assert_eq!(status.status.kind, Kind::Idle, "no working after reopen");
            assert_eq!(status.status.finished, was.finished);
        }
    }
}

#[tokio::test]
async fn d5_attached_shutdown_stops_owner_held_agents_after_reopen() {
    for reopen in [false, true] {
        let logs = tempfile::tempdir().unwrap();
        let child = logs.path().join("child");
        let script = logs.path().join("child.sh");
        std::fs::write(
            &script,
            format!("echo $$ > '{}'; exec sleep 1000\n", child.display()),
        )
        .unwrap();
        let argv = serde_json::to_string(&["sh", script.to_str().unwrap()]).unwrap();
        let fake = [
            (daemon::CORE_PERSIST, ""),
            ("FAKE_CLAUDE_CHILD_PROCESS", argv.as_str()),
        ];
        let mut project = daemon::start(&fake);
        let c = project.client().await;
        project.spawn_agent(&c).await;
        let child_pid = daemon::poll_until("the Agent's child PID", async || {
            std::fs::read_to_string(&child)
                .ok()?
                .trim()
                .parse::<u32>()
                .ok()
        })
        .await;
        let listed: Vec<contracts::terminal::TerminalInfo> =
            serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap();
        let pid = listed[0].program_pid.unwrap();
        drop(c);
        if reopen {
            project.restart(&fake);
        }
        assert!(alive(pid), "original Agent is live before App exit");
        assert!(alive(child_pid), "its child is live before App exit");
        project.close().await;
        for pid in [pid, child_pid] {
            assert!(
                !alive(pid),
                "program {pid} outlived attached shutdown (reopen={reopen})"
            );
        }
    }
}

fn alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn restart_on_new_sockets<'a>(
    project: &mut daemon::Project,
    fake: &[(&'a str, &'a str)],
    sockets: &'a [std::path::PathBuf],
) {
    for socket in sockets {
        let mut reopened = fake.to_vec();
        reopened.push(("RUPD_SOCKET", socket.to_str().unwrap()));
        project.restart(&reopened);
        assert_eq!(project.socket(), socket);
    }
}

#[tokio::test]
async fn m9949_a_restart_on_a_new_socket_keeps_the_agents_live() {
    let logs = tempfile::tempdir().unwrap();
    let launches = logs.path().join("launches");
    let fake = [
        (daemon::CORE_PERSIST, ""),
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
    ];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let mut events = project.subscribed().await;
    let agent = project.spawn_agent(&c).await;
    wait_until_idle(
        &mut events,
        std::slice::from_ref(&agent.id),
        std::time::Instant::now() + Duration::from_secs(30),
    )
    .await
    .unwrap();
    drop(c);

    let sockets = [
        logs.path().join("second.sock"),
        logs.path().join("third.sock"),
    ];
    restart_on_new_sockets(&mut project, &fake, &sockets);

    let c = project.client().await;
    let node = rail_tree(&c)
        .await
        .into_iter()
        .find(|n| n.id == agent.id)
        .unwrap();
    assert_ne!(node.status().map(|s| s.kind), Some(Kind::Done));
    let listed: Vec<contracts::terminal::TerminalInfo> =
        serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap();
    assert_eq!(listed.iter().filter(|t| t.running).count(), 1);
    assert!(node.terminal_id().is_some());
    assert!(
        c.request("agent.resume", json!({"id": agent.id}))
            .await
            .is_err(),
        "a live Agent is not resumed"
    );
    assert_eq!(
        std::fs::read_to_string(launches).unwrap().lines().count(),
        1
    );
}

#[tokio::test]
async fn m9949_a_gone_owner_still_closes_its_agent() {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let agent = project.spawn_agent(&c).await;
    let listed: Vec<contracts::terminal::TerminalInfo> =
        serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap();
    let pid = listed[0].program_pid.unwrap();
    drop(c);
    project.crash();
    assert!(
        std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .unwrap()
            .success()
    );
    let moved = tempfile::tempdir().unwrap();
    let socket = moved.path().join("second.sock");
    restart_on_new_sockets(&mut project, &fake, std::slice::from_ref(&socket));

    let c = project.client().await;
    let node = rail_tree(&c)
        .await
        .into_iter()
        .find(|n| n.id == agent.id)
        .unwrap();
    assert_eq!(node.status().map(|s| s.kind), Some(Kind::Error));
    assert!(node.terminal_id().is_none());
}

#[tokio::test]
async fn m9949_a_report_over_the_old_socket_reaches_the_door() {
    a_hook_over_the_first_socket_moves_the_rail(
        tempfile::tempdir().unwrap(),
        PERMISSION,
        OwnerRecord::KeepsSocket,
    )
    .await;
}

#[tokio::test]
async fn m9949_a_forked_restart_keeps_a_live_child_hook_moving_its_state() {
    a_hook_over_the_first_socket_moves_the_rail(forked(), PERMISSION, OwnerRecord::KeepsSocket)
        .await;
}

#[tokio::test]
async fn m9949_b_a_typed_prompt_over_an_unrecorded_socket_reaches_the_new_daemon() {
    a_hook_over_the_first_socket_moves_the_rail(forked(), TYPED_PROMPT, OwnerRecord::NamesNoSocket)
        .await;
}

#[derive(PartialEq)]
enum OwnerRecord {
    KeepsSocket,
    NamesNoSocket,
}

struct Hook {
    event: &'static str,
    payload: &'static [u8],
    moves_to: Kind,
}

const PERMISSION: Hook = Hook {
    event: "PermissionRequest",
    payload: br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#,
    moves_to: Kind::NeedsYou,
};

const TYPED_PROMPT: Hook = Hook {
    event: "UserPromptSubmit",
    payload: br#"{"hook_event_name":"UserPromptSubmit","prompt":"go on"}"#,
    moves_to: Kind::Working,
};

fn forked() -> tempfile::TempDir {
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join("fork.json"), r#"{"name":"Dev"}"#).unwrap();
    data
}

async fn a_hook_over_the_first_socket_moves_the_rail(
    data: tempfile::TempDir,
    hook: Hook,
    record: OwnerRecord,
) {
    let logs = tempfile::tempdir().unwrap();
    let launches = logs.path().join("launches");
    let fake = [
        (daemon::CORE_PERSIST, ""),
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
    ];
    let mut project = daemon::start_in(tempfile::tempdir().unwrap(), data, &fake);
    let c = project.client().await;
    let mut events = project.subscribed().await;
    let agent = project.spawn_agent(&c).await;
    wait_until_idle(
        &mut events,
        std::slice::from_ref(&agent.id),
        std::time::Instant::now() + Duration::from_secs(30),
    )
    .await
    .unwrap();
    let (settings, _) = daemon::launched_files(&launches).remove(0);
    let first = project.socket().to_owned();
    drop(c);
    if record == OwnerRecord::NamesNoSocket {
        project.crash();
        let file = project
            .data_dir()
            .join("owners")
            .join(format!("{}.json", agent.id));
        let mut record: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        record["socket"] = Value::Null;
        std::fs::write(&file, serde_json::to_vec(&record).unwrap()).unwrap();
    }
    let sockets = [
        logs.path().join("second.sock"),
        logs.path().join("third.sock"),
    ];
    restart_on_new_sockets(&mut project, &fake, &sockets);

    let mut events = project.subscribed().await;
    let mut command = tokio::process::Command::new("sh")
        .args([
            "-c",
            settings["hooks"][hook.event][0]["hooks"][0]["command"]
                .as_str()
                .unwrap(),
        ])
        .env("RUPD_SOCKET", &first)
        .env("RUPQ_DIR", project.dir.path().join("rupq"))
        .envs(
            settings["env"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(key, value)| (key, value.as_str().unwrap())),
        )
        .stdin(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    command
        .stdin
        .take()
        .unwrap()
        .write_all(hook.payload)
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_secs(30), command.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    project
        .next_named("the hook's Status", &mut events, |data| match data {
            EventData::AgentStatus(status)
                if status.id == agent.id && status.status.kind == hook.moves_to =>
            {
                Some(())
            }
            _ => None,
        })
        .await;
}

async fn open_shell(c: &rpc::Client, workstream: Option<&str>) -> (String, u32) {
    let opened = c
        .request("terminal.open", json!({"workstream": workstream}))
        .await
        .unwrap();
    let id = opened["terminal_id"].as_str().unwrap().to_owned();
    let pid = daemon::poll_until("the shell's pid", async || {
        terminals(c)
            .await
            .into_iter()
            .find(|t| t.id == id)
            .and_then(|t| t.program_pid)
    })
    .await;
    (id, pid)
}

async fn terminals(c: &rpc::Client) -> Vec<contracts::terminal::TerminalInfo> {
    serde_json::from_value(c.request("terminal.list", Value::Null).await.unwrap()).unwrap()
}

fn reopen(project: &mut daemon::Project, fake: &[(&str, &str)], terminate: bool) {
    if terminate {
        std::process::Command::new("kill")
            .args(["-TERM", &project.pid().to_string()])
            .status()
            .unwrap();
    }
    project.restart(fake);
}

async fn user_shells_survive(terminate: bool) {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let w = c
        .request("rail.createWorkstream", json!({"name":"Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let agent = project.spawn_agent(&c).await;
    let (_, in_w) = open_shell(&c, Some(&w)).await;
    let (_, in_project) = open_shell(&c, None).await;
    drop(c);
    reopen(&mut project, &fake, terminate);
    let c = project.client().await;
    let mut listed = terminals(&c).await;
    let mut owners: Vec<(Option<String>, Option<u32>)> = listed
        .iter()
        .filter(|t| t.owner.as_deref() != Some(agent.id.as_str()) && t.owner.is_some())
        .map(|t| (t.owner.clone(), t.program_pid))
        .collect();
    owners.sort();
    let mut want = vec![
        (Some(w.clone()), Some(in_w)),
        (
            Some(project.dir.path().to_string_lossy().into_owned()),
            Some(in_project),
        ),
    ];
    want.sort();
    assert_eq!(
        owners, want,
        "each shell is back once with its pid and owner"
    );
    assert!(alive(in_w) && alive(in_project));
    listed.retain(|t| t.owner.as_deref() == Some(w.as_str()));
    c.request("terminal.close", json!({"id": listed[0].id}))
        .await
        .unwrap();
    ended(in_w).await;
    drop(c);
    project.close().await;
    ended(in_project).await;
}

async fn ended(pid: u32) {
    daemon::poll_until("the shell to end", async || (!alive(pid)).then_some(())).await;
}

#[tokio::test]
async fn d6a_a_user_opened_terminal_survives_a_killed_daemon_with_its_shell() {
    user_shells_survive(false).await;
}

#[tokio::test]
async fn d6a_a_user_opened_terminal_survives_a_terminated_daemon_with_its_shell() {
    user_shells_survive(true).await;
}

#[tokio::test]
async fn d6a_a_user_opened_terminal_whose_shell_ended_does_not_come_back() {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let (id, pid) = open_shell(&c, None).await;
    c.request("terminal.write", json!({"id": id, "data": "ZXhpdA0="}))
        .await
        .unwrap();
    ended(pid).await;
    drop(c);
    project.restart(&fake);
    let c = project.client().await;
    assert!(terminals(&c).await.is_empty());
}

#[tokio::test]
async fn d6a_a_second_reopen_lists_each_user_opened_terminal_once() {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let (_, pid) = open_shell(&c, None).await;
    drop(c);
    for _ in 0..2 {
        project.restart(&fake);
        let c = project.client().await;
        let listed = terminals(&c).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].program_pid, Some(pid));
    }
}

#[tokio::test]
async fn d6a_an_attached_shutdown_leaves_no_user_opened_shell() {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let (_, pid) = open_shell(&c, None).await;
    drop(c);
    project.restart(&fake);
    project.close().await;
    ended(pid).await;
}

struct Shells {
    pids: [u32; 2],
}

async fn open_two_shells(c: &rpc::Client) -> Shells {
    let workstream = c
        .request("rail.createWorkstream", json!({"name":"Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (_, in_workstream) = open_shell(c, Some(&workstream)).await;
    let (_, in_project) = open_shell(c, None).await;
    Shells {
        pids: [in_workstream, in_project],
    }
}

async fn listed_pids(c: &rpc::Client) -> Vec<u32> {
    let mut pids: Vec<u32> = terminals(c)
        .await
        .iter()
        .filter_map(|t| t.program_pid)
        .collect();
    pids.sort();
    pids
}

impl Shells {
    async fn are_listed(&self, c: &rpc::Client) {
        let mut want = self.pids.to_vec();
        want.sort();
        assert_eq!(listed_pids(c).await, want, "each shell is back once");
    }

    async fn are_left_alone(&self, c: &rpc::Client) {
        assert_eq!(listed_pids(c).await, Vec::<u32>::new(), "neither is listed");
        assert!(self.pids.into_iter().all(alive), "both still run");
    }

    async fn end(self, project: &mut daemon::Project) {
        project.close().await;
        for pid in self.pids {
            ended(pid).await;
        }
    }
}

fn fork_of(project: &daemon::Project) -> String {
    let fork = project.data.path().join("fork");
    std::fs::create_dir_all(&fork).unwrap();
    std::fs::write(fork.join("fork.json"), r#"{"name":"Dev"}"#).unwrap();
    fork.to_str().unwrap().to_owned()
}

#[tokio::test]
async fn fop5978g_a_forks_own_user_opened_terminals_come_back_and_take_input() {
    let fake = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start_in(tempfile::tempdir().unwrap(), forked(), &fake);
    let c = project.client().await;
    let shells = open_two_shells(&c).await;
    drop(c);
    project.restart(&fake);
    let c = project.client().await;
    shells.are_listed(&c).await;
    for terminal in terminals(&c).await {
        use base64::Engine;
        let marker = project.dir.path().join(format!("typed-{}", terminal.id));
        let line = format!("echo typed > '{}'\r", marker.display());
        let data = base64::engine::general_purpose::STANDARD.encode(line);
        c.request("terminal.write", json!({"id": terminal.id, "data": data}))
            .await
            .unwrap();
        daemon::poll_until("the shell to run the input", async || {
            std::fs::read_to_string(&marker)
                .is_ok_and(|text| text == "typed\n")
                .then_some(())
        })
        .await;
    }
    drop(c);
    shells.end(&mut project).await;
}

#[tokio::test]
async fn fop5978g_a_fork_leaves_the_live_apps_user_opened_shells_alone() {
    let live = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&live);
    let c = project.client().await;
    let shells = open_two_shells(&c).await;
    drop(c);
    let fork = fork_of(&project);
    project.restart(&[live[0], ("ROUNDUP_DATA_DIR", &fork)]);
    let c = project.client().await;
    shells.are_left_alone(&c).await;
    drop(c);
    project.restart(&live);
    let c = project.client().await;
    shells.are_listed(&c).await;
    drop(c);
    shells.end(&mut project).await;
}

#[tokio::test]
async fn fop5978g_the_live_app_leaves_a_forks_user_opened_shells_alone() {
    let live = [(daemon::CORE_PERSIST, "")];
    let mut project = daemon::start(&live);
    let fork = fork_of(&project);
    let forked = [live[0], ("ROUNDUP_DATA_DIR", fork.as_str())];
    project.restart(&forked);
    let c = project.client().await;
    let shells = open_two_shells(&c).await;
    drop(c);
    project.restart(&live);
    let c = project.client().await;
    shells.are_left_alone(&c).await;
    drop(c);
    project.restart(&forked);
    let c = project.client().await;
    shells.are_listed(&c).await;
    drop(c);
    shells.end(&mut project).await;
}
