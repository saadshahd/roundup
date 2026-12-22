#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::process::Output;

use rupd::test_support::request_of;
use serde_json::{Value, json};

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;
#[path = "common/output.rs"]
mod output;
#[path = "common/stand_in.rs"]
mod stand_in;
use output::{code, err, out};
use stand_in::{Run, on, stand_in};

#[tokio::test]
async fn i16_models_list_prints_the_daemons_models() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("models.sock");
    let engines =
        json!({"engines":[{"id":"claude-code","label":"Claude Code","models":[],"efforts":[]}]});
    let mut seen = stand_in(&socket, vec![("models.list", engines.clone())]);
    let output = on(&socket).rup(&["models", "list"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        serde_json::from_str::<Value>(&out(&output)).unwrap(),
        engines
    );
    request_of(&mut seen, "models.list").await;
    while let Ok(request) = seen.try_recv() {
        assert_ne!(request["method"], "action.list");
    }
}

#[tokio::test]
async fn i16_an_extension_named_models_keeps_its_own_commands() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let row = json!({"name":"models.status","label":"Status","keys":"","args":[],"available":true,"source":"user","summary":"Show status"});
    let mut seen = stand_in(
        &socket,
        vec![
            ("action.list", json!([row])),
            ("action.run", json!({"status":"done"})),
        ],
    );
    let output = on(&socket).rup(&["models", "status"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    request_of(&mut seen, "action.run").await;
}

#[tokio::test]
async fn i16_spawn_help_names_models_list() {
    let dir = tempfile::tempdir().unwrap();
    let help = out(&on(&dir.path().join("none.sock"))
        .rup(&["help", "agent", "spawn"])
        .await);
    assert!(help.contains("rup models list"), "{help}");
}

#[tokio::test]
async fn i17_a_bare_owner_name_is_sent_as_a_string() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("owner.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = run
        .rup(&["todo", "assign", "5", "--owner", "Climb 10185 Mac Perf"])
        .await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "todo.assign").await;
    let quoted = run
        .rup(&["todo", "assign", "5", "--owner", "\"Climb 10185 Mac Perf\""])
        .await;
    assert_eq!(code(&quoted), 0, "{}", err(&quoted));
    assert_eq!(request_of(&mut seen, "todo.assign").await, bare);
    assert_eq!(bare["owner"], "Climb 10185 Mac Perf");
}

#[tokio::test]
async fn i17_null_and_object_owners_are_still_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("json.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    run.rup(&["todo", "assign", "5", "--owner", "null"]).await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        Value::Null
    );
    let object = r#"{"kind":"user","id":"user"}"#;
    run.rup(&["todo", "assign", "5", "--owner", object]).await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        json!({"kind":"user","id":"user"})
    );
}

#[tokio::test]
async fn i17_a_broken_object_owner_is_bad_usage() {
    let dir = tempfile::tempdir().unwrap();
    let output = on(&dir.path().join("none.sock"))
        .rup(&["todo", "assign", "5", "--owner", "{nope"])
        .await;
    assert_eq!(code(&output), 2);
    assert!(err(&output).contains("--owner"), "{}", err(&output));
}

const REPORT: [&str; 6] = ["message", "report", "k", "d", "r", "n"];

fn report_with(state: &str) -> Vec<String> {
    let mut args: Vec<String> = REPORT.iter().map(|s| (*s).to_owned()).collect();
    for part in [
        "--target",
        r#"{"id":"t","revision":"1"}"#,
        "--check",
        r#"{"kind":"unsupported","source":"s"}"#,
        "--state",
        state,
    ] {
        args.push(part.to_owned());
    }
    args
}

async fn report(run: &Run, state: &str) -> Output {
    let args = report_with(state);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run.rup(&args).await
}

#[tokio::test]
async fn i10767_a_bare_state_name_is_sent_as_a_string() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("state.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = report(&run, "reported").await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "message.report").await;
    assert_eq!(bare["state"], "reported");
}

#[tokio::test]
async fn i10767_a_quoted_state_is_still_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("quoted.sock");
    let mut seen = stand_in(&socket, Vec::new());
    let run = on(&socket);
    let bare = report(&run, "reported").await;
    assert_eq!(code(&bare), 0, "{}", err(&bare));
    let bare = request_of(&mut seen, "message.report").await;
    let quoted = report(&run, "\"reported\"").await;
    assert_eq!(code(&quoted), 0, "{}", err(&quoted));
    assert_eq!(request_of(&mut seen, "message.report").await, bare);
}

#[tokio::test]
async fn i10767_a_broken_object_state_is_bad_usage() {
    let dir = tempfile::tempdir().unwrap();
    let output = report(&on(&dir.path().join("none.sock")), "{nope").await;
    assert_eq!(code(&output), 2);
    assert!(err(&output).contains("--state"), "{}", err(&output));
}

#[tokio::test]
async fn i10767_report_help_shows_a_bare_state_example() {
    let dir = tempfile::tempdir().unwrap();
    let text = out(&on(&dir.path().join("none.sock"))
        .rup(&["help", "message", "report"])
        .await);
    let example = text.rsplit("Example:\n").next().unwrap();
    assert!(example.contains("--state reported"), "{example}");
}

#[tokio::test]
async fn i18_the_cli_prints_truncated_before_beside_next() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("read.sock");
    let read = json!({"from":90,"next":120,"text":"x","truncated":false,"truncated_before":90});
    let _seen = stand_in(&socket, vec![("terminal.read", read)]);
    let output = on(&socket)
        .rup(&["terminal", "read", "3", "--after", "0"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        err(&output).contains("truncated_before: 90"),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn i18_read_inside_the_buffer_has_no_truncated_before() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("read.sock");
    let read = json!({"from":90,"next":120,"text":"x","truncated":false});
    let _seen = stand_in(&socket, vec![("terminal.read", read)]);
    let output = on(&socket)
        .rup(&["terminal", "read", "3", "--after", "90"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        !err(&output).contains("truncated_before"),
        "{}",
        err(&output)
    );
}
