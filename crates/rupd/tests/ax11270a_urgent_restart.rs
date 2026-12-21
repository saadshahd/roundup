#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/idle.rs"]
mod idle;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use idle::idle;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

async fn working(run: &child_run::Run) {
    idle(run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"long"}}),
        )
        .await
        .unwrap();
}

async fn send(run: &child_run::Run, body: &str, urgent: bool) -> Value {
    let mut params = json!({"to": run.child, "kind": "note", "body": body});
    if urgent {
        params["urgent"] = json!(true);
    }
    run.user.request("message.send", params).await.unwrap()
}

fn tool_hook(run: &child_run::Run) -> String {
    let launches =
        std::fs::read_to_string(run.dir.path().join(format!("launches-{}.jsonl", run.child)))
            .unwrap();
    let argv =
        serde_json::from_str::<Value>(launches.lines().next().unwrap()).unwrap()["argv"].clone();
    let argv: Vec<&str> = argv
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    let at = argv.iter().position(|a| *a == "--settings").unwrap();
    let settings: Value = serde_json::from_slice(&std::fs::read(argv[at + 1]).unwrap()).unwrap();
    settings["hooks"]["PreToolUse"][0]["hooks"][1]["command"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn run_hook(run: &child_run::Run) -> String {
    let mut child = Command::new("sh")
        .args(["-c", &tool_hook(run)])
        .env("RUPD_SOCKET", &run.daemon.socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            json!({"hook_event_name":"PreToolUse"})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

async fn status_of(run: &child_run::Run, id: &Value) -> Value {
    run.user
        .request("message.get", json!({"id": id}))
        .await
        .unwrap()["status"]
        .clone()
}

async fn restarted(run: &mut child_run::Run) {
    run.daemon.leave_survivors();
    let _ = run.daemon.child.kill();
    let _ = run.daemon.child.wait();
    let _ = std::fs::remove_file(&run.daemon.socket);
    run.daemon = child_run::launch(run.dir.path(), run.data.path());
    run.user = std::sync::Arc::new(rpc::Client::connect(&run.daemon.socket).await.unwrap());
}

#[tokio::test]
async fn ax11270a_an_urgent_message_pending_across_a_restart_is_delivered_at_the_next_hook_once() {
    let mut run = child_run::Run::start().await;
    working(&run).await;
    let sent = send(&run, "stop the dialogs now", true).await;
    assert_eq!(sent["status"], "pending", "{sent}");
    restarted(&mut run).await;
    assert_eq!(status_of(&run, &sent["id"]).await, "pending");
    let printed: Value = serde_json::from_str(&run_hook(&run)).unwrap();
    let context = printed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(context.contains("stop the dialogs now"), "{printed}");
    assert_eq!(status_of(&run, &sent["id"]).await, "delivered");
    assert_eq!(run_hook(&run), "", "delivered once");
    run.finish().await;
}

#[tokio::test]
async fn ax11270a_a_message_without_urgent_stays_idle_only_across_a_restart() {
    let mut run = child_run::Run::start().await;
    working(&run).await;
    let sent = send(&run, "when you are free", false).await;
    restarted(&mut run).await;
    assert_eq!(run_hook(&run), "");
    assert_eq!(status_of(&run, &sent["id"]).await, "pending");
    run.finish().await;
}
