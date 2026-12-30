#![allow(clippy::disallowed_methods)]
use crate::{daemon_run, output};
use std::path::Path;

use rupd::test_support::recv;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use daemon_run::{on, start_daemon};
use output::{code, err, out};

async fn fake_app(
    socket: &Path,
    rows: Value,
    run: Value,
) -> (std::sync::Arc<rpc::Client>, mpsc::UnboundedReceiver<Value>) {
    let mut app = rpc::Client::connect(socket).await.unwrap();
    let mut asked = app.take_requests().unwrap();
    app.request("action.serve", Value::Null).await.unwrap();
    let (seen, runs) = mpsc::unbounded_channel();
    let app = std::sync::Arc::new(app);
    let answering = std::sync::Arc::clone(&app);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let result = match request["method"].as_str() {
                Some("action.list") => rows.clone(),
                _ => {
                    let _ = seen.send(request["params"].clone());
                    run.clone()
                }
            };
            let line = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
            answering.reply(&line).await.unwrap();
        }
    });
    (app, runs)
}

fn action_rows() -> Value {
    json!([
        {"name":"agent.new-with-prompt","label":"New agent with prompt","keys":"⇧⌘N","args":[{"key":"prompt","type":"string"}],"available":true},
        {"name":"agent.new","label":"New agent","keys":"⌘N","args":[],"available":true},
        {"name":"todo.assign-slot","label":"Assign slot","keys":"1-9","args":[{"key":"slot","type":"integer","required":true,"min":1,"max":9}],"available":true},
        {"name":"rail.remove","label":"Remove","keys":"⌫","args":[],"available":false,"cause":"needs a Rail row"}
    ])
}

#[tokio::test]
async fn na11_actions_prints_one_line_per_action() {
    let project = start_daemon().await;
    let _app = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let output = on(&project.socket).acting_as(None).rup(&["actions"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    let lines: Vec<String> = out(&output).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        [
            "agent.new-with-prompt [prompt=<string>]  ⇧⌘N",
            "agent.new  ⌘N",
            "todo.assign-slot slot=<integer>  1-9",
            "rail.remove  ⌫  unavailable: needs a Rail row",
        ]
    );
}

#[tokio::test]
async fn na11_actions_json_is_the_result_alone() {
    let project = start_daemon().await;
    let _app = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["actions", "--json"])
        .await;
    assert_eq!(code(&output), 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out(&output)).unwrap(),
        action_rows()
    );
}

const APP_CLOSED_TEXT: &str = "rup: the roundup App is not open (APP_CLOSED)\nopen the roundup App and run `rup actions` again\n";

#[tokio::test]
async fn na11_actions_with_no_app_names_cause_and_fix() {
    let project = start_daemon().await;
    let output = on(&project.socket).acting_as(None).rup(&["actions"]).await;
    assert_eq!(code(&output), 1);
    assert!(out(&output).is_empty());
    assert_eq!(err(&output), APP_CLOSED_TEXT);
}

#[tokio::test]
async fn na12_do_sends_name_and_pairs_and_prints_the_result() {
    let project = start_daemon().await;
    let (_app, mut runs) = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let run = on(&project.socket).acting_as(None);
    let output = run
        .rup(&["do", "agent.new-with-prompt", "prompt=a=b c"])
        .await;
    assert_eq!((code(&output), out(&output)), (0, "done\n".to_owned()));
    assert_eq!(
        recv("the App to run an action", &mut runs).await,
        json!({"name":"agent.new-with-prompt","args":[{"key":"prompt","value":"a=b c"}]})
    );
    let piped = run
        .with_stdin(b"from stdin")
        .rup(&["do", "agent.new-with-prompt", "prompt=-"])
        .await;
    assert_eq!(code(&piped), 0, "{}", err(&piped));
    assert_eq!(
        recv("the App to run an action", &mut runs).await["args"][0]["value"],
        "from stdin"
    );
}

#[tokio::test]
async fn na12_awaiting_is_printed() {
    let project = start_daemon().await;
    let _app = fake_app(&project.socket, action_rows(), json!({"status":"awaiting"})).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["do", "agent.new"])
        .await;
    assert_eq!(code(&output), 0);
    assert!(out(&output).starts_with("awaiting: "), "{}", out(&output));
}

#[tokio::test]
async fn na12_unknown_name_suggests_the_closest() {
    let project = start_daemon().await;
    let (_app, mut runs) = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["do", "agent.nw"])
        .await;
    assert_eq!(code(&output), 1);
    assert_eq!(
        err(&output),
        "rup: unknown action \"agent.nw\"\ndid you mean \"agent.new\"?\nrun \"rup actions\"\n"
    );
    assert!(runs.try_recv().is_err());
}

#[tokio::test]
async fn na12_unknown_or_bad_argument_exits_1_naming_it() {
    let project = start_daemon().await;
    let (_app, mut runs) = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let run = on(&project.socket).acting_as(None);
    for (args, needle) in [
        (
            &["do", "agent.new", "colour=red"][..],
            "unknown argument \"colour\"",
        ),
        (&["do", "todo.assign-slot"], "missing argument \"slot\""),
        (&["do", "todo.assign-slot", "slot=x"], "argument \"slot\""),
        (&["do", "todo.assign-slot", "slot=12"], "from 1 to 9"),
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 1, "{args:?}");
        assert!(err(&output).contains(needle), "{}", err(&output));
    }
    assert!(runs.try_recv().is_err());
}

#[tokio::test]
async fn na12_malformed_pairs_exit_2_before_any_call() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("no-daemon")).acting_as(None);
    for args in [
        &["do", "agent.new", "prompt"][..],
        &["do", "agent.new", "=x"],
        &["do", "agent.new", "a=1", "a=2"],
        &["do"],
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 2, "{args:?}: {}", err(&output));
        assert!(out(&output).is_empty());
    }
}

#[tokio::test]
async fn na12_do_with_no_app_names_cause_and_fix() {
    let project = start_daemon().await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["do", "agent.new"])
        .await;
    assert_eq!(code(&output), 1);
    assert!(out(&output).is_empty());
    assert_eq!(err(&output), APP_CLOSED_TEXT);
}

#[tokio::test]
async fn na12_an_agent_shell_is_refused() {
    let project = start_daemon().await;
    let (_app, mut runs) = fake_app(&project.socket, action_rows(), json!({"status":"done"})).await;
    let output = on(&project.socket).rup(&["do", "agent.new"]).await;
    assert_eq!(code(&output), 1);
    assert!(err(&output).contains("(FORBIDDEN)"), "{}", err(&output));
    assert!(runs.try_recv().is_err());
}

#[tokio::test]
async fn na13_help_lists_actions_and_do_with_examples() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let help = out(&run.rup(&["help"]).await);
    assert!(help.contains("rup actions [--json]") && help.contains("rup do <name> [key=value]..."));
    for args in [
        &["help", "actions"][..],
        &["actions", "--help"],
        &["help", "do"],
        &["do", "--help"],
    ] {
        let output = run.rup(args).await;
        let text = out(&output);
        assert_eq!(code(&output), 0, "{args:?}");
        assert!(
            text.contains("Usage: rup ") && text.contains("Example:\n  rup "),
            "{text}"
        );
    }
}

struct Listing {
    _dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    lists: mpsc::UnboundedReceiver<Value>,
    runs: mpsc::UnboundedReceiver<Value>,
}

async fn listing(rows: Value) -> Listing {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    let (listed, lists) = mpsc::unbounded_channel();
    let (ran, runs) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (rows, listed, ran) = (rows.clone(), listed.clone(), ran.clone());
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = match request["method"].as_str() {
                        Some("action.list") => {
                            let _ = listed.send(request["params"].clone());
                            rows.clone()
                        }
                        Some("action.run") => {
                            let _ = ran.send(request["params"].clone());
                            json!({"status":"done"})
                        }
                        _ => Value::Null,
                    };
                    let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
                    write
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                }
            });
        }
    });
    Listing {
        _dir: dir,
        socket,
        lists,
        runs,
    }
}

fn hum_rows() -> Value {
    json!([
        {"name":"agent.new","label":"New agent","keys":"⌘N","args":[],"available":true},
        {"name":"hum.report","label":"Report","keys":"","summary":"Report how a step ended","available":true,"source":"user",
         "args":[{"key":"step","type":"string","required":true},{"key":"outcome","type":"choice","options":["done","stuck"]}]},
        {"name":"hum.setup","label":"Setup","keys":"","summary":"Start hum's setup again","available":true,"source":"user","args":[]}
    ])
}

#[tokio::test]
async fn hu61_an_extension_command_runs_its_action_as_the_caller() {
    let mut project = listing(hum_rows()).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["hum", "report", "--step", "build a thing", "--outcome=done"])
        .await;
    assert_eq!(
        (code(&output), out(&output)),
        (0, "done\n".to_owned()),
        "{}",
        err(&output)
    );
    assert_eq!(
        recv("the Daemon to run an action", &mut project.runs).await,
        json!({"name":"hum.report","args":[{"key":"step","value":"build a thing"},{"key":"outcome","value":"done"}]})
    );
}

#[tokio::test]
async fn hu61_rup_help_lists_extension_commands() {
    let project = listing(hum_rows()).await;
    let run = on(&project.socket).acting_as(None);
    let listed = out(&run.rup(&["help"]).await);
    assert!(
        listed.contains("rup hum report --step <string> [--outcome <done|stuck>]"),
        "{listed}"
    );
    assert!(listed.contains("Start hum's setup again"), "{listed}");
    let described = run.rup(&["help", "hum"]).await;
    assert_eq!(code(&described), 0, "{}", err(&described));
    assert_eq!(
        out(&described),
        "    rup hum report --step <string> [--outcome <done|stuck>]\n        Report how a step ended\n    rup hum setup\n        Start hum's setup again\n"
    );
}

#[tokio::test]
async fn hu61_a_command_of_an_extension_that_is_off_fails_naming_it() {
    let project = listing(action_rows()).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["hum", "setup"])
        .await;
    assert_eq!(code(&output), 1);
    assert!(
        err(&output).contains("Extension \"hum\" is off in this Project or not loaded"),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn hu61_a_bad_argument_exits_2_with_usage() {
    let mut project = listing(hum_rows()).await;
    let run = on(&project.socket).acting_as(None);
    for args in [
        &["hum", "report"][..],
        &["hum", "report", "--step", "s", "--colour", "red"],
        &["hum", "report", "--step", "s", "--outcome", "lost"],
        &["hum", "report", "--step"],
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 2, "{args:?}: {}", err(&output));
        assert!(
            err(&output).contains("usage: rup hum report --step <string> [--outcome <done|stuck>]"),
            "{}",
            err(&output)
        );
    }
    assert!(project.runs.try_recv().is_err());
}

#[tokio::test]
async fn hu137_rup_passes_extensions_only() {
    let mut project = listing(hum_rows()).await;
    let run = on(&project.socket).acting_as(None);
    for args in [
        &["hum", "report", "--step", "s"][..],
        &["help"],
        &["help", "hum"],
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 0, "{args:?}: {}", err(&output));
        assert_eq!(
            recv("the extensions-only list", &mut project.lists).await,
            json!({"extensionsOnly": true}),
            "{args:?}"
        );
    }
}

fn unreachable() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("none.sock");
    (dir, socket)
}

#[tokio::test]
async fn hu218_an_extension_command_prints_the_connection_error() {
    let (_dir, socket) = unreachable();
    let output = on(&socket)
        .acting_as(None)
        .rup(&["hum", "step-ended", "--event", "done"])
        .await;
    assert_ne!(code(&output), 0);
    assert!(
        !err(&output).contains("unknown command"),
        "{}",
        err(&output)
    );
    assert!(!err(&output).trim().is_empty());
}

#[tokio::test]
async fn hu218_rup_help_prints_the_connection_error() {
    let (_dir, socket) = unreachable();
    let output = on(&socket).acting_as(None).rup(&["help", "hum"]).await;
    assert_ne!(code(&output), 0);
    assert!(
        !err(&output).contains("unknown command"),
        "{}",
        err(&output)
    );
    assert!(!err(&output).trim().is_empty());
}

#[tokio::test]
async fn hu218_bare_help_prints_the_built_in_help_and_the_error() {
    let (_dir, socket) = unreachable();
    let output = on(&socket).acting_as(None).rup(&["help"]).await;
    assert!(
        out(&output).contains("the command line of roundup"),
        "{}",
        out(&output)
    );
    assert!(!err(&output).trim().is_empty());
}

#[tokio::test]
async fn hu218_a_reached_daemon_still_gives_unknown_command() {
    let project = listing(hum_rows()).await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["hum", "nope"])
        .await;
    assert_eq!(code(&output), 2);
    assert!(
        err(&output).contains("has no command \"nope\""),
        "{}",
        err(&output)
    );
}
