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
use std::time::Duration;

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

async fn stop(run: &child_run::Run) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"Stop"}}),
        )
        .await
        .unwrap();
}

async fn received(run: &child_run::Run) -> String {
    let path = run.dir.path().join(format!("received-{}.jsonl", run.child));
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&path)
                && !text.is_empty()
            {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_default()
}

async fn status_of(run: &child_run::Run, id: &Value) -> Value {
    run.user
        .request("message.get", json!({"id": id}))
        .await
        .unwrap()["status"]
        .clone()
}

#[tokio::test]
async fn ax11208a_an_urgent_message_is_delivered_in_the_next_hook_of_a_working_agent_once() {
    let run = child_run::Run::start().await;
    working(&run).await;
    let sent = send(&run, "stop the dialogs now", true).await;
    assert_eq!(sent["status"], "pending", "{sent}");
    let printed: Value = serde_json::from_str(&run_hook(&run)).unwrap();
    let context = printed["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(context.contains("stop the dialogs now"), "{printed}");
    assert_eq!(printed["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    assert_eq!(status_of(&run, &sent["id"]).await, "delivered");
    assert_eq!(run_hook(&run), "", "delivered once");
    stop(&run).await;
    idle(&run).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!received(&run).await.contains("stop the dialogs now"));
    run.finish().await;
}

#[tokio::test]
async fn ax11208a_a_message_without_urgent_still_waits_for_idle() {
    let run = child_run::Run::start().await;
    working(&run).await;
    let sent = send(&run, "when you are free", false).await;
    assert_eq!(run_hook(&run), "");
    assert_eq!(status_of(&run, &sent["id"]).await, "pending");
    stop(&run).await;
    assert!(received(&run).await.contains("when you are free"));
    run.finish().await;
}

#[tokio::test]
async fn ax11208a_urgent_to_an_agent_without_context_hooks_is_queued_and_says_waiting() {
    let run = child_run::Run::start().await;
    working(&run).await;
    let sent = send(&run, "urgent but hookless", true).await;
    assert_eq!(sent["status"], "pending", "{sent}");
    assert!(sent["waiting"].as_str().unwrap().contains("busy"), "{sent}");
    stop(&run).await;
    assert!(received(&run).await.contains("urgent but hookless"));
    let status = tokio::time::timeout(child_run::BOUND, async {
        loop {
            let status = status_of(&run, &sent["id"]).await;
            if status == "delivered" {
                return status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_default();
    assert_eq!(status, "delivered");
    run.finish().await;
}
