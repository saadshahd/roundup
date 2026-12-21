#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

use rmcp::ServiceExt;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::mpsc;

#[path = "common/served.rs"]
mod common;

use common::Served;

const BOUND: Duration = Duration::from_secs(30);

struct Run {
    socket: PathBuf,
    agent: Option<String>,
    stdin: Option<Vec<u8>>,
}

fn on(socket: &Path) -> Run {
    Run {
        socket: socket.to_owned(),
        agent: Some("a1".into()),
        stdin: None,
    }
}

impl Run {
    fn acting_as(self, agent: Option<&str>) -> Self {
        Run {
            agent: agent.map(str::to_owned),
            ..self
        }
    }

    fn with_stdin(self, stdin: &[u8]) -> Self {
        Run {
            stdin: Some(stdin.to_vec()),
            ..self
        }
    }

    async fn rup(&self, args: &[&str]) -> Output {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"));
        command
            .args(args)
            .env("RUPD_SOCKET", &self.socket)
            .env_remove("ROUNDUP_AGENT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(agent) = &self.agent {
            command.env("ROUNDUP_AGENT", agent);
        }
        let mut child = command.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        if let Some(bytes) = &self.stdin {
            stdin.write_all(bytes).await.unwrap();
        }
        drop(stdin);
        tokio::time::timeout(BOUND, child.wait_with_output())
            .await
            .expect("rup ended")
            .unwrap()
    }
}

fn out(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn err(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn code(output: &Output) -> i32 {
    output.status.code().unwrap()
}

struct Project {
    _served: Served,
    socket: PathBuf,
}

async fn start_daemon() -> Project {
    let served = Served::start("#!/bin/sh\nexit 0\n", &[]).await;
    let socket = served.socket();
    Project {
        _served: served,
        socket,
    }
}

fn stand_in(
    socket: &Path,
    door: bool,
    replies: Vec<(&'static str, Value)>,
    mute: &'static [&'static str],
) -> mpsc::UnboundedReceiver<Value> {
    let listener = UnixListener::bind(socket).unwrap();
    let (seen, requests) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (seen, replies) = (seen.clone(), replies.clone());
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let method = request["method"].as_str().unwrap().to_owned();
                    let _ = seen.send(request.clone());
                    if mute.contains(&method.as_str()) {
                        continue;
                    }
                    let result = match method.as_str() {
                        "rail.tree" if door => {
                            json!([{"id":"a1","kind":"workstream","name":"Door","parent":null,"order":0,"can_resume":false,"stray":[]}])
                        }
                        "rail.tree" => json!([]),
                        other => replies
                            .iter()
                            .find(|(name, _)| *name == other)
                            .map_or(Value::Null, |(_, reply)| reply.clone()),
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
    requests
}

async fn request_of(requests: &mut mpsc::UnboundedReceiver<Value>, method: &str) -> Value {
    loop {
        let request = requests.recv().await.expect("the stand-in saw the call");
        if request["method"] == method {
            return request["params"].clone();
        }
    }
}

async fn mcp_tools(socket: &Path) -> Vec<(String, Value)> {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["mcp", "a1"])
        .env("RUPD_SOCKET", socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let client = tokio::time::timeout(BOUND, ().serve(transport))
        .await
        .unwrap()
        .unwrap();
    let tools = client.list_all_tools().await.unwrap();
    tools
        .into_iter()
        .map(|tool| {
            (
                tool.name.to_string(),
                Value::Object((*tool.input_schema).clone()),
            )
        })
        .collect()
}

fn squash(name: &str) -> String {
    name.chars()
        .filter(|ch| !matches!(ch, '_' | '-' | ' '))
        .collect::<String>()
        .to_lowercase()
}

fn listed_commands(help: &str) -> Vec<(String, bool)> {
    let commands = help.split("Commands:").nth(1).unwrap();
    let commands = commands.split("\n  streams\n").next().unwrap();
    let lines: Vec<&str> = commands.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with("    rup "))
        .map(|(at, line)| {
            (
                line.trim().to_owned(),
                lines[at + 1].trim_end().ends_with("[Door only]"),
            )
        })
        .collect()
}

fn command_key(usage: &str) -> String {
    let usage = usage.replacen("rup todo ref ", "rup todo ", 1);
    let usage = usage.replacen("todo add ", "todo addref ", 1);
    let usage = usage.replacen("todo remove ", "todo removeref ", 1);
    let mut words = usage.split_whitespace().skip(1).take(2);
    squash(&format!(
        "{}{}",
        words.next().unwrap(),
        words.next().unwrap()
    ))
}

fn tool_key(name: &str) -> String {
    squash(name)
}

#[tokio::test]
async fn i2_every_spelling_of_help_prints_the_same_text_on_stdout_and_exits_0() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let first = run.rup(&[]).await;
    assert_eq!(code(&first), 0);
    assert!(err(&first).is_empty());
    for spelling in [&["help"][..], &["-h"], &["--help"]] {
        let output = run.rup(spelling).await;
        assert_eq!(
            (code(&output), out(&output), err(&output)),
            (0, out(&first), String::new())
        );
    }
}

#[tokio::test]
async fn i2_help_has_the_four_parts_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let help = out(&on(&dir.path().join("none")).rup(&["help"]).await);
    let at = |needle: &str| help.find(needle).unwrap_or_else(|| panic!("{needle}"));
    assert!(at("roundup") < at("Examples:"));
    assert!(at("Examples:") < at("Commands:"));
    assert!(at("Commands:") < at("Exit codes:"));
    for line in ["0  done", "1  failed", "2  bad usage"] {
        assert!(help[at("Exit codes:")..].contains(line), "{line}");
    }
}

#[tokio::test]
async fn i2_a_mistyped_command_suggests_the_closest_and_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let typo = run.rup(&["padd"]).await;
    assert_eq!(code(&typo), 2);
    assert!(out(&typo).is_empty());
    let text = err(&typo);
    assert!(text.contains("rup: unknown command \"padd\""), "{text}");
    assert!(text.contains("did you mean \"pad\"?"), "{text}");
    assert!(text.contains("run \"rup help\""), "{text}");
    let verb = err(&run.rup(&["pad", "raed"]).await);
    assert!(verb.contains("did you mean \"pad read\"?"), "{verb}");
}

#[tokio::test]
async fn i2_help_alone_teaches_every_command() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    let help = out(&run.rup(&["help"]).await);
    for (usage, _) in listed_commands(&help) {
        let words: Vec<&str> = usage.split_whitespace().collect();
        let noun = out(&run.rup(&["help", words[1]]).await);
        assert!(noun.contains(words[2]), "{usage}");
        let one = run.rup(&["help", words[1], words[2]]).await;
        assert_eq!(code(&one), 0, "{usage}");
        assert!(
            out(&one).contains(&format!("Usage: rup {} {}", words[1], words[2])),
            "{usage}"
        );
    }
    let events = out(&run.rup(&["help", "events"]).await);
    assert!(
        events.contains("Usage: rup events") && events.contains("--follow"),
        "{events}"
    );
}

#[tokio::test]
async fn i3_stdout_is_the_text_the_mcp_tool_returns() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    assert_eq!(
        code(
            &run.rup(&["pad", "create", "notes", "--text", "hi there"])
                .await
        ),
        0
    );
    let shown = out(&run.rup(&["pad", "read", "notes"]).await);
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(["mcp", "a1"])
        .env("RUPD_SOCKET", &project.socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let client = ().serve(transport).await.unwrap();
    let request = rmcp::model::CallToolRequestParams::new("pad_read")
        .with_arguments(json!({"name": "notes"}).as_object().unwrap().clone());
    let result = client.call_tool(request).await.unwrap();
    let mcp = &result.content[0].as_text().unwrap().text;
    assert_eq!(shown, format!("{mcp}\n"));
    let listed = out(&run.rup(&["pad", "list"]).await);
    assert_eq!(listed.lines().count(), 1, "one line per item: {listed}");
}

#[tokio::test]
async fn i3_json_prints_the_result_alone() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    run.rup(&["pad", "create", "notes", "--text", "hi"]).await;
    let output = run.rup(&["pad", "read", "notes", "--json"]).await;
    let parsed: Value = serde_json::from_str(&out(&output)).unwrap();
    assert_eq!(parsed["text"], "hi");
    assert!(err(&output).is_empty());
    let list = out(&run.rup(&["--json", "pad", "list"]).await);
    assert!(serde_json::from_str::<Value>(&list).unwrap().is_array());
    let failed = run.rup(&["pad", "read", "missing", "--json"]).await;
    assert!(out(&failed).is_empty() && err(&failed).starts_with("rup: "));
}

#[tokio::test]
async fn i3_a_daemon_error_is_on_stderr_with_what_to_do_next_and_exits_1() {
    let project = start_daemon().await;
    let failed = on(&project.socket).rup(&["pad", "read", "missing"]).await;
    assert_eq!(code(&failed), 1);
    assert!(out(&failed).is_empty());
    let lines: Vec<String> = err(&failed).lines().map(str::to_owned).collect();
    assert!(
        lines[0].starts_with("rup: ") && lines[0].ends_with("(NOT_FOUND)"),
        "{lines:?}"
    );
    assert_eq!(lines[1], "list them with `rup pad list`");
}

#[tokio::test]
async fn i3_no_daemon_names_the_socket_and_exits_1() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");
    let failed = on(&socket).rup(&["pad", "list"]).await;
    assert_eq!(code(&failed), 1);
    assert!(out(&failed).is_empty());
    assert!(
        err(&failed).contains(&socket.display().to_string()),
        "{}",
        err(&failed)
    );
}

#[tokio::test]
async fn i4_exit_codes_are_0_1_and_2_as_the_help_lists() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    assert_eq!(code(&run.rup(&["pad", "list"]).await), 0);
    assert_eq!(code(&run.rup(&["pad", "read", "missing"]).await), 1);
    assert_eq!(code(&run.rup(&["pad", "read"]).await), 2);
    assert_eq!(
        code(&run.rup(&["terminal", "read", "3", "--after", "x"]).await),
        2
    );
    assert_eq!(code(&run.rup(&["pad", "list", "--bogus"]).await), 2);
}

#[tokio::test]
async fn i4_a_hook_command_with_bad_usage_exits_1_not_2() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("none"));
    for hook in ["signal", "context", "permission"] {
        for extra in [&[][..], &["a1", "b2"], &["--bogus"]] {
            let args: Vec<&str> = std::iter::once(hook).chain(extra.iter().copied()).collect();
            let output = run.rup(&args).await;
            assert_ne!(code(&output), 2, "{args:?}");
            if hook != "context" {
                assert_eq!(code(&output), 1, "{args:?}");
            }
        }
    }
}

#[tokio::test]
async fn pva5_a_permission_hook_with_no_daemon_prints_nothing_and_exits_0() {
    let dir = tempfile::tempdir().unwrap();
    let prompt = br#"{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
    let output = on(&dir.path().join("none"))
        .with_stdin(prompt)
        .rup(&["permission", "a1"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(out(&output), "");
}

#[tokio::test]
async fn i5_a_call_is_the_touch_of_the_agent_named() {
    let project = start_daemon().await;
    let by = on(&project.socket).acting_as(Some("a7"));
    assert_eq!(code(&by.rup(&["pad", "create", "notes"]).await), 0);
    let history = out(&by
        .rup(&["provenance", "history", "pad:notes", "--json"])
        .await);
    let touches: Value = serde_json::from_str(&history).unwrap();
    assert_eq!(touches[0]["actor"]["id"], "a7", "{touches}");
}

#[tokio::test]
async fn i5_the_agent_flag_overrides_the_variable() {
    let project = start_daemon().await;
    let run = on(&project.socket).acting_as(Some("a8"));
    run.rup(&["pad", "create", "notes", "--agent", "a9"]).await;
    let history = out(&run
        .rup(&["--json", "provenance", "history", "pad:notes"])
        .await);
    let touches: Value = serde_json::from_str(&history).unwrap();
    assert_eq!(touches[0]["actor"]["id"], "a9", "{touches}");
}

#[tokio::test]
async fn i5_no_agent_id_says_so_and_exits_2() {
    let project = start_daemon().await;
    let output = on(&project.socket)
        .acting_as(None)
        .rup(&["pad", "list"])
        .await;
    assert_eq!(code(&output), 2);
    assert!(
        err(&output).contains("rup: no Agent id: run it in an Agent's shell, or pass --agent <id>"),
        "{}",
        err(&output)
    );
}

#[tokio::test]
async fn i5_a_door_gets_the_door_only_commands() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("door.sock");
    let mut seen = stand_in(&socket, true, Vec::new(), &[]);
    let run = on(&socket);
    assert_eq!(code(&run.rup(&["agent", "digest"]).await), 0);
    assert_eq!(
        request_of(&mut seen, "agent.digest").await,
        json!({"id": "a1"})
    );
}

#[tokio::test]
async fn i6_terminal_write_types_the_text_and_presses_enter() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let output = on(&socket).rup(&["terminal", "write", "3", "héllo"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    let params = request_of(&mut seen, "terminal.write").await;
    assert_eq!(params["id"], "3");
    assert_eq!(decode(&params), "héllo\r".as_bytes());
    assert_eq!(out(&output), "accepted terminal write\n");
}

fn decode(params: &Value) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(params["data"].as_str().unwrap())
        .unwrap()
}

#[tokio::test]
async fn i6_no_enter_leaves_enter_out_and_base64_sends_the_raw_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    run.rup(&["terminal", "write", "3", "hi", "--no-enter"])
        .await;
    assert_eq!(
        decode(&request_of(&mut seen, "terminal.write").await),
        b"hi"
    );
    run.rup(&["terminal", "write", "3", "--base64", "AAEC"])
        .await;
    assert_eq!(
        decode(&request_of(&mut seen, "terminal.write").await),
        [0, 1, 2]
    );
}

#[tokio::test]
async fn i6_base64_and_no_enter_together_are_bad_usage() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _seen = stand_in(&socket, false, Vec::new(), &[]);
    let output = on(&socket)
        .rup(&["terminal", "write", "3", "--base64", "AAEC", "--no-enter"])
        .await;
    assert_eq!(code(&output), 2);
}

#[tokio::test]
async fn i6_agent_prompt_sends_text_and_enter() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let output = on(&socket)
        .rup(&["agent", "prompt", "child", "do it"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        request_of(&mut seen, "agent.prompt").await,
        json!({"id": "child", "text": "do it"})
    );
}

#[tokio::test]
async fn i6_a_dash_reads_the_text_from_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let body = "line one\nline \"two\" $HOME\n";
    let run = on(&socket).with_stdin(body.as_bytes());
    for (args, method, field) in [
        (&["pad", "write", "notes", "-"][..], "pad.write", "text"),
        (&["pad", "append", "notes", "-"], "pad.append", "text"),
        (
            &["message", "send", "child", "note", "-"],
            "message.send",
            "body",
        ),
        (&["agent", "prompt", "child", "-"], "agent.prompt", "text"),
        (
            &[
                "agent",
                "spawn",
                "/tmp",
                "--order",
                r#"{"kind":"clarification","question":"q"}"#,
                "--prompt",
                "-",
            ],
            "agent.spawn",
            "prompt",
        ),
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 0, "{args:?}: {}", err(&output));
        let params = request_of(&mut seen, method).await;
        assert_eq!(params[field], body, "{args:?}: {params}");
    }
    let order = r#"{"kind":"clarification","question":"long question"}"#;
    let output = on(&socket)
        .with_stdin(order.as_bytes())
        .rup(&["agent", "spawn", "/tmp", "--order", "-"])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    let params = request_of(&mut seen, "agent.spawn").await;
    assert_eq!(
        params["order"],
        serde_json::from_str::<Value>(order).unwrap()
    );
    let output = run.rup(&["terminal", "write", "3", "-"]).await;
    assert_eq!(
        decode(&request_of(&mut seen, "terminal.write").await),
        format!("{body}\r").as_bytes()
    );
    assert_eq!(code(&output), 0);
}

#[tokio::test]
async fn a8645e_rup_agent_spawn_and_agent_spawn_take_a_pin() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let pin = r#"{"facts":["a","b"],"draft":"d"}"#;
    let output = on(&socket)
        .rup(&["agent", "spawn", "/tmp", "--pin", pin])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        request_of(&mut seen, "agent.spawn").await["pin"],
        json!({"facts": ["a", "b"], "draft": "d"})
    );
}

#[tokio::test]
async fn st1_rup_spawn_sends_settings() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let file = dir.path().join("settings.json");
    std::fs::write(&file, r#"{"permissions":{"deny":["Bash"]}}"#).unwrap();
    let at_file = format!("@{}", file.display());
    for (arg, want) in [
        (r#"{"env":{"A":"1"}}"#, json!({"env": {"A": "1"}})),
        (at_file.as_str(), json!({"permissions": {"deny": ["Bash"]}})),
    ] {
        let output = on(&socket)
            .rup(&["agent", "spawn", "/tmp", "--settings", arg])
            .await;
        assert_eq!(code(&output), 0, "{}", err(&output));
        assert_eq!(request_of(&mut seen, "agent.spawn").await["settings"], want);
    }
    let output = on(&socket)
        .rup(&["agent", "spawn", "/tmp", "--settings", "@/no/such/file"])
        .await;
    assert_eq!(code(&output), 2);
}

#[tokio::test]
async fn i6_invalid_utf8_on_stdin_exits_2() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _seen = stand_in(&socket, false, Vec::new(), &[]);
    let output = on(&socket)
        .with_stdin(&[0xff, 0xfe])
        .rup(&["pad", "write", "notes", "-"])
        .await;
    assert_eq!(code(&output), 2);
}
fn terminal_reply() -> Value {
    json!({"from": 0, "next": 5, "text": "hello", "truncated": true})
}

#[tokio::test]
async fn i7_read_prints_text_on_stdout_and_next_on_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(
        &socket,
        false,
        vec![("terminal.read", terminal_reply())],
        &[],
    );
    let output = on(&socket)
        .rup(&["terminal", "read", "3", "--after", "120"])
        .await;
    assert_eq!((out(&output).as_str(), code(&output)), ("hello", 0));
    assert_eq!(err(&output), "next: 5\ntruncated\n");
    assert_eq!(
        request_of(&mut seen, "terminal.read").await,
        json!({"id": "3", "after": 120, "reader": "a1"})
    );
}

#[tokio::test]
async fn i7_read_json_has_next_in_the_result() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _seen = stand_in(
        &socket,
        false,
        vec![("terminal.read", terminal_reply())],
        &[],
    );
    let output = on(&socket).rup(&["terminal", "read", "3", "--json"]).await;
    assert_eq!(
        serde_json::from_str::<Value>(&out(&output)).unwrap(),
        terminal_reply()
    );
    assert!(err(&output).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn i7_a_loop_of_reads_from_next_misses_and_repeats_nothing() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let spawned = run
        .rup(&[
            "terminal",
            "spawn",
            "/",
            "80",
            "24",
            "--env",
            "{}",
            "--command",
            "/bin/sh",
            "--command",
            "-c",
            "--command",
            "head -c 40000 /dev/zero | tr '\\0' x; sleep 30",
            "--json",
        ])
        .await;
    assert_eq!(code(&spawned), 0, "{}", err(&spawned));
    let id = serde_json::from_str::<Value>(&out(&spawned)).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (mut after, mut got, mut longest) = (0u64, 0usize, 0usize);
    let started = Instant::now();
    while got < 40_000 && started.elapsed() < Duration::from_secs(20) {
        let output = run
            .rup(&["terminal", "read", &id, "--after", &after.to_string()])
            .await;
        assert_eq!(code(&output), 0, "{}", err(&output));
        let text = out(&output);
        longest = longest.max(text.len());
        got += text.len();
        let next = err(&output)
            .lines()
            .find_map(|line| line.strip_prefix("next: ").map(str::to_owned))
            .unwrap();
        after = next.parse().unwrap();
        assert!(
            text.chars().all(|ch| ch == 'x' || ch == '\r' || ch == '\n'),
            "{text:?}"
        );
        if text.is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    assert!(longest <= 16_384, "{longest}");
    assert!(got >= 40_000, "{got}");
}

#[tokio::test]
async fn i7_a_reply_over_the_cap_is_cut_as_over_mcp() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let spawned = run
        .rup(&[
            "terminal",
            "spawn",
            "/",
            "80",
            "24",
            "--env",
            "{}",
            "--command",
            "/bin/sh",
            "--command",
            "-c",
            "--command",
            "head -c 40000 /dev/zero | tr '\\0' x; sleep 30",
            "--json",
        ])
        .await;
    let id = serde_json::from_str::<Value>(&out(&spawned)).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let started = Instant::now();
    loop {
        let output = run.rup(&["terminal", "read", &id]).await;
        if err(&output).contains("truncated") {
            assert_eq!(out(&output).len(), 16_384);
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "never truncated"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn i7_a_daemon_that_never_answers_exits_1_in_ten_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _seen = stand_in(&socket, false, Vec::new(), &["terminal.read"]);
    let started = Instant::now();
    let output = on(&socket).rup(&["terminal", "read", "3"]).await;
    assert_eq!(code(&output), 1);
    assert!(
        err(&output).contains("no answer within 10 s"),
        "{}",
        err(&output)
    );
    assert!(started.elapsed() >= Duration::from_secs(10));
    assert!(started.elapsed() < Duration::from_secs(14));
}

#[tokio::test]
async fn b48_the_cli_prints_why() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let _requests = stand_in(
        &socket,
        false,
        vec![(
            "agent.wake",
            json!({"id": 7, "fired": false, "why": "already working"}),
        )],
        &[],
    );
    let plain = on(&socket).rup(&["agent", "wake", "3"]).await;
    assert_eq!(code(&plain), 0, "{}", err(&plain));
    assert_eq!(out(&plain), "woken: 7\nwhy: already working\n");
}

#[tokio::test]
async fn b45_the_cli_command_is_the_tool_and_exits_by_the_table() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let mut requests = stand_in(
        &socket,
        false,
        vec![("agent.wake", json!({"id": 7, "fired": false}))],
        &[],
    );
    let run = on(&socket);
    let plain = run.rup(&["agent", "wake", "3", "4", "--any"]).await;
    assert_eq!(code(&plain), 0, "{}", err(&plain));
    assert_eq!(out(&plain).trim(), "woken: 7");
    assert_eq!(
        request_of(&mut requests, "agent.wake").await,
        json!({"ids": ["3", "4"], "any": true})
    );
    let json_out = run.rup(&["agent", "wake", "3", "--json"]).await;
    let parsed: Value = serde_json::from_str(&out(&json_out)).unwrap();
    assert_eq!(parsed, json!({"id": 7, "fired": false}));
    assert_eq!(code(&run.rup(&["agent", "wake"]).await), 2);
    let gone = dir.path().join("absent.sock");
    assert_eq!(code(&on(&gone).rup(&["agent", "wake", "3"]).await), 1);
}

#[tokio::test]
async fn b56a_the_cli_flag_is_the_param() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let mut requests = stand_in(
        &socket,
        false,
        vec![("agent.wake", json!({"id": 9, "fired": false}))],
        &[],
    );
    let run = on(&socket);
    let ok = run.rup(&["agent", "wake", "3", "--within", "5"]).await;
    assert_eq!(code(&ok), 0, "{}", err(&ok));
    assert_eq!(
        request_of(&mut requests, "agent.wake").await,
        json!({"ids": ["3"], "within": 5})
    );
    for bad in ["abc", "1.5"] {
        assert_eq!(
            code(&run.rup(&["agent", "wake", "3", "--within", bad]).await),
            2,
            "non-number {bad} exits 2"
        );
    }
    let daemon_dir = tempfile::tempdir().unwrap();
    let daemon_sock = daemon_dir.path().join("real.sock");
    let _daemon = common::serve(daemon_dir.path(), &daemon_sock);
    let live = on(&daemon_sock);
    for out_of_range in ["0", "1441", "-3"] {
        let refused = live
            .rup(&["agent", "wake", "3", "--within", out_of_range])
            .await;
        assert_eq!(
            code(&refused),
            1,
            "out-of-range {out_of_range} exits 1: {}",
            err(&refused)
        );
        assert!(
            err(&refused).contains("INVALID_PARAMS"),
            "{out_of_range}: {}",
            err(&refused)
        );
    }
}

#[tokio::test]
async fn a2693a_cli_and_mcp_forward_the_resume_mode() {
    for mode in ["normal", "yolo"] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("resume.sock");
        let mut requests = stand_in(&socket, false, Vec::new(), &[]);
        let output = on(&socket)
            .rup(&["agent", "resume", "child", "--mode", mode])
            .await;
        assert_eq!(code(&output), 0, "{}", err(&output));
        let request = request_of(&mut requests, "agent.resume").await;
        assert_eq!(request, json!({"id":"child","mode":mode}));
        let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
            .args(["mcp", "a1"])
            .env("RUPD_SOCKET", &socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
        let shim = tokio::time::timeout(BOUND, ().serve(transport))
            .await
            .unwrap()
            .unwrap();
        let result = shim
            .call_tool(
                rmcp::model::CallToolRequestParams::new("agent_resume").with_arguments(
                    json!({"id":"child","mode":mode})
                        .as_object()
                        .unwrap()
                        .clone(),
                ),
            )
            .await
            .unwrap();
        assert_ne!(result.is_error, Some(true));
        let request = request_of(&mut requests, "agent.resume").await;
        assert_eq!(request, json!({"id":"child","mode":mode}));
    }
}
#[path = "cli/rail_names.rs"]
mod rail_names;
#[tokio::test]
async fn t21_the_cli_comment_is_the_same_call() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    assert_eq!(code(&run.rup(&["todo", "create", "ship"]).await), 0);
    let said = run
        .rup(&["todo", "comment", "1", "which branch?", "--json"])
        .await;
    assert_eq!(code(&said), 0, "{}", err(&said));
    let comment: Value = serde_json::from_str(&out(&said)).unwrap();
    assert_eq!(comment["author"]["kind"], "agent");
    assert_eq!(comment["author"]["id"], "a1");
    assert_eq!(comment["body"], "which branch?");
}

#[path = "cli/tool_catalogue.rs"]
mod tool_catalogue;

#[path = "cli/boards.rs"]
mod boards;
#[path = "cli/kill_fields.rs"]
mod kill_fields;
#[path = "cli/pads.rs"]
mod pads;

#[tokio::test]
async fn i13_root_help_shows_agent_context_and_todo_list() {
    let dir = tempfile::tempdir().unwrap();
    let help = out(&on(&dir.path().join("none")).rup(&["help"]).await);
    let examples = &help[help.find("Examples:").unwrap()..help.find("Commands:").unwrap()];
    let listed = listed_commands(&help);
    for form in ["rup agent context", "rup todo list"] {
        assert!(examples.lines().any(|line| line.trim() == form), "{form}");
        let words: Vec<&str> = form.split_whitespace().collect();
        assert!(
            listed.iter().any(|(usage, _)| {
                let parts: Vec<&str> = usage.split_whitespace().collect();
                parts.get(..3) == Some(&words[..])
            }),
            "{form}"
        );
    }
}

#[tokio::test]
async fn i13_agent_spawn_help_example_is_a_minimal_accepted_work_order() {
    let rail = common::NamedRail::start().await;
    let run = on(&rail.served.socket()).acting_as(Some(&rail.door));
    let long = out(&run.rup(&["help", "agent", "spawn"]).await);
    assert_eq!(long, out(&run.rup(&["agent", "spawn", "--help"]).await));
    for word in ["kind", "`work`", "`clarification`"] {
        assert!(long.contains(word), "{word}");
    }
    let example = long
        .lines()
        .find(|line| line.trim_start().starts_with("rup agent spawn /"))
        .unwrap();
    let order = example.split('\'').nth(1).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(order).unwrap(),
        json!({"kind": "work", "ask": "<text>", "limits": []})
    );
    let cwd = rail.served.dir.path().to_str().unwrap();
    let output = run
        .rup(&["agent", "spawn", cwd, "--role", "job", "--order", order])
        .await;
    assert_eq!(code(&output), 0, "{}", err(&output));
}

#[path = "cli/ax11230c.rs"]
mod ax11230c;
#[path = "cli/cw2_scout_role.rs"]
mod cw2_scout_role;
#[path = "cli/hb3_agent_refs.rs"]
mod hb3_agent_refs;
#[path = "cli/json_flag_help.rs"]
mod json_flag_help;
