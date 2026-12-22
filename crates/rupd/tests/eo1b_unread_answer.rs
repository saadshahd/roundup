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
use tokio::io::AsyncWriteExt;

const TEXT: &str = "the answer";

async fn hang_up_after(run: &child_run::Run, method: &str, params: &Value) {
    let mut caller = tokio::net::UnixStream::connect(&run.daemon.socket)
        .await
        .unwrap();
    let line = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
    caller
        .write_all(format!("{line}\n").as_bytes())
        .await
        .unwrap();
}

async fn submitted(run: &child_run::Run) -> usize {
    run.screen().await.matches("SUBMITTED").count()
}

async fn submits(run: &child_run::Run, count: usize) {
    tokio::time::timeout(child_run::BOUND, async {
        while submitted(run).await < count {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the Agent never took prompt {count}"));
}

async fn held(run: &child_run::Run) -> Vec<Value> {
    run.user
        .request("message.list", json!({"to": run.child}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"] == TEXT)
        .cloned()
        .collect()
}

#[tokio::test]
async fn eo1b_a_prompt_resent_after_the_caller_hung_up_is_typed_once() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("order-submit"), "").unwrap();
        std::fs::write(project.join("hot-cpu"), "0").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    let prompt = json!({"id":run.child,"text":TEXT});
    hang_up_after(&run, "agent.prompt", &prompt).await;
    submits(&run, 1).await;
    idle(&run).await;
    run.user.request("agent.prompt", &prompt).await.unwrap();
    assert_eq!(submitted(&run).await, 1, "the resend typed the text again");
    assert!(held(&run).await.is_empty(), "the resend became a Message");
    run.user.request("agent.prompt", &prompt).await.unwrap();
    submits(&run, 2).await;
    run.finish().await;
}

#[tokio::test]
async fn eo1b_a_message_resent_after_the_caller_hung_up_is_one_message() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    let send = json!({"to":run.child,"kind":"note","body":TEXT});
    hang_up_after(&run, "message.send", &send).await;
    let first = tokio::time::timeout(child_run::BOUND, async {
        loop {
            match held(&run).await.first() {
                Some(first) if first["status"] == "delivered" => break first["id"].clone(),
                _ => tokio::task::yield_now().await,
            }
        }
    })
    .await
    .unwrap();
    let again = run.user.request("message.send", &send).await.unwrap();
    assert_eq!(again["id"], first, "{again}");
    assert_eq!(held(&run).await.len(), 1);
    run.finish().await;
}
