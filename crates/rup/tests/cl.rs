#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]
#[path = "e2e/daemon.rs"]
mod daemon;

use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::Duration;

use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use serde_json::{Value, json};
use tokio::net::UnixListener;

struct Project {
    dir: tempfile::TempDir,
    socket: PathBuf,
}

fn start_daemon() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    Project { dir, socket }
}

async fn rup(socket: Option<&Path>, home: &Path, args: &[&str]) -> Output {
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
    command.args(args).env("HOME", home).stdin(Stdio::null());
    match socket {
        Some(socket) => command.env("RUPD_SOCKET", socket),
        None => command.env_remove("RUPD_SOCKET"),
    };
    tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .unwrap()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

#[tokio::test]
async fn cl1_ping_names_the_daemon_its_socket_and_its_project() {
    let project = start_daemon();

    let out = rup(Some(&project.socket), project.dir.path(), &["ping"]).await;

    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        stdout(&out),
        format!(
            "rupd {} at {} for {}\n",
            std::process::id(),
            project.socket.display(),
            project.dir.path().display()
        )
    );
}

#[tokio::test]
async fn cl1_ping_without_a_daemon_names_the_default_socket() {
    let home = tempfile::tempdir().unwrap();

    let out = rup(None, home.path(), &["ping"]).await;

    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.contains(&home.path().join(".roundup/rupd.sock").display().to_string()));
}

#[tokio::test]
async fn cl1_ping_json_holds_the_actor_the_socket_and_the_reply() {
    let project = start_daemon();

    let out = rup(
        Some(&project.socket),
        project.dir.path(),
        &["--json", "ping"],
    )
    .await;

    let printed: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(printed["socket"], project.socket.display().to_string());
    assert_eq!(printed["result"]["pong"], true);
    assert_eq!(printed["result"]["pid"], std::process::id());
}

#[tokio::test]
async fn cl2_json_prints_who_rup_acted_as() {
    let project = start_daemon();

    let user = rup(
        Some(&project.socket),
        project.dir.path(),
        &["--json", "ping"],
    )
    .await;

    let printed: Value = serde_json::from_str(&stdout(&user)).unwrap();
    assert_eq!(
        printed["actor"],
        json!({"kind": "user", "id": "you", "parent": null})
    );
}

#[tokio::test]
async fn cl2_json_before_mcp_exits_2() {
    let project = start_daemon();

    let json_mcp = rup(
        Some(&project.socket),
        project.dir.path(),
        &["--json", "mcp"],
    )
    .await;

    assert_eq!(json_mcp.status.code(), Some(2));
}

#[tokio::test]
async fn cl4_help_lists_each_command_and_who_may_run_it() {
    let home = tempfile::tempdir().unwrap();

    for args in [&["help"][..], &["--help"], &[]] {
        let out = rup(None, home.path(), args).await;
        assert_eq!(out.status.code(), Some(0), "{args:?}");
        let help = stdout(&out);
        let lines: Vec<&str> = help.lines().collect();
        for (command, who) in [
            ("ping", "User: yes"),
            ("mcp", "User: yes"),
            ("signal", "User: no"),
            ("context", "User: no"),
        ] {
            let at = lines
                .iter()
                .position(|l| l.trim_start().starts_with(command))
                .unwrap_or_else(|| panic!("{command} in {help}"));
            assert!(lines[at + 1].contains(who), "{command}: {}", lines[at + 1]);
        }
        assert!(!help.contains("--as"));
        for word in ["--json", "RUPD_SOCKET", "~/.roundup/rupd.sock", "rup ping"] {
            assert!(help.contains(word), "{word}");
        }
    }
}

#[tokio::test]
async fn cl4_an_unknown_command_exits_2_with_the_help() {
    let home = tempfile::tempdir().unwrap();

    let out = rup(None, home.path(), &["padd"]).await;

    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("rup: unknown command \"padd\"\n"));
    assert!(stderr(&out).contains("User: yes"));
    assert!(stdout(&out).is_empty());
}

#[path = "common/served.rs"]
mod common;

#[tokio::test]
async fn cl2706a_outside_callers_read_current_rail_names() {
    let fx = common::NamedRail::start().await;
    for prefix in [vec!["mcp"]] {
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
            .args(prefix)
            .env("RUPD_SOCKET", fx.served.socket())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        let shim = tokio::time::timeout(Duration::from_secs(20), ().serve(transport))
            .await
            .unwrap()
            .unwrap();
        let tools = shim.list_all_tools().await.unwrap();
        assert!(!tools.iter().any(|tool| tool.name == "workstream_handoff"));
        for renamed in [false, true] {
            let name = if renamed { "Planning" } else { "Research" };
            if renamed {
                fx.rename().await;
            } else {
                for (id, name) in [
                    (&fx.door, "Research"),
                    (&fx.child, "Writer"),
                    (&fx.peer, "Reviewer"),
                ] {
                    fx.user
                        .request("rail.rename", json!({"id":id,"name":name}))
                        .await
                        .unwrap();
                }
            }
            for (tool, args) in [
                ("rail_move", json!({"id":fx.door,"parent":null,"index":0})),
                ("rail_tree", json!({})),
            ] {
                let result = shim
                    .call_tool(
                        CallToolRequestParams::new(tool)
                            .with_arguments(args.as_object().unwrap().clone()),
                    )
                    .await
                    .unwrap();
                assert_eq!(result.is_error, Some(false), "{result:?}");
                let raw = &result.content[0].as_text().unwrap().text;
                match tool {
                    "rail_move" => assert_eq!(raw, &format!("moved {name} to Project root")),
                    "rail_tree" => {
                        let nodes: Value = serde_json::from_str(raw).unwrap();
                        assert_eq!(nodes[0]["name"], name);
                        assert!(
                            nodes
                                .as_array()
                                .unwrap()
                                .iter()
                                .filter(|node| !node["parent"].is_null())
                                .all(|node| node["parent_name"] == name)
                        );
                    }
                    _ => unreachable!(),
                }
            }
            let disposable = fx.spawn("Disposable").await;
            let discarded_name = if renamed { "Archived" } else { "Disposable" };
            if renamed {
                fx.user
                    .request(
                        "rail.rename",
                        json!({"id":disposable,"name":discarded_name}),
                    )
                    .await
                    .unwrap();
            }
            let discarded = shim
                .call_tool(
                    CallToolRequestParams::new("agent_discard")
                        .with_arguments(json!({"id":disposable}).as_object().unwrap().clone()),
                )
                .await
                .unwrap();
            assert_eq!(discarded.is_error, Some(false), "{discarded:?}");
            assert_eq!(
                discarded.content[0].as_text().unwrap().text,
                format!("discarded Worktree of Agent {discarded_name}")
            );
            let nodes = fx.user.request("rail.tree", ()).await.unwrap();
            assert!(
                nodes
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|node| node["id"] != disposable)
            );
            let forbidden = shim
                .call_tool(CallToolRequestParams::new("agent_context"))
                .await
                .unwrap();
            assert_eq!(forbidden.is_error, Some(true));
        }
    }
}

#[tokio::test]
async fn cl2706a_help_explains_rail_names() {
    let project = start_daemon();
    for args in [vec![], vec!["help"], vec!["--help"], vec!["-h"]] {
        let output = rup(Some(&project.socket), project.dir.path(), &args).await;
        assert_eq!(output.status.code(), Some(0));
        let help = stdout(&output);
        assert!(
            help.contains("Rail name")
                && help.contains("--json")
                && help.contains("IDs remain command arguments"),
            "{help}"
        );
    }
}
