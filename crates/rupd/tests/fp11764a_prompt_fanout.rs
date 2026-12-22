#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use rupd::test_support::Call;
use serde_json::{Value, json};
use std::time::Duration;

const TEXT: &str = "Yes, go on.";
const AGENTS: usize = 12;
const MISSING: usize = 3;

fn written(screen: &str, text: &str) -> usize {
    let bytes: Vec<u8> = screen
        .split("BYTE:")
        .skip(1)
        .filter_map(|chunk| u8::from_str_radix(chunk.get(..2)?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).matches(text).count()
}

async fn screen(run: &child_run::Run, terminal: &Value) -> String {
    run.user
        .call("terminal.read", json!({"id":terminal,"after":0}))
        .await
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn fleet(run: &child_run::Run) -> Vec<Value> {
    let mut nodes = vec![json!({
        "id": run.child, "terminal_id": run.terminal, "attempt": run.attempt,
    })];
    for n in 1..AGENTS {
        let node = run
            .user
            .call(
                "agent.spawn",
                json!({"name":format!("child{n}"),"cwd":run.dir.path(),"parent":run.door}),
            )
            .await
            .unwrap();
        nodes.push(node);
    }
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            let idle = tree
                .as_array()
                .unwrap()
                .iter()
                .filter(|node| {
                    nodes.iter().any(|n| n["id"] == node["id"]) && node["status"]["kind"] == "idle"
                })
                .count();
            if idle == AGENTS {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    for node in &nodes {
        rupd_harness::agent_spool_drained(run.dir.path(), node["id"].as_str().unwrap()).await;
    }
    nodes
}

async fn fanout(missing: usize) -> (Vec<Result<Value, rpc::RpcError>>, Vec<usize>) {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("steer-bound-ms"), "300").unwrap();
        std::fs::write(project.join("receipt-bound-ms"), "4000").unwrap();
    })
    .await;
    let nodes = fleet(&run).await;
    let tasks: Vec<_> = nodes
        .iter()
        .enumerate()
        .map(|(n, node)| {
            let user = std::sync::Arc::clone(&run.user);
            let node = node.clone();
            tokio::spawn(async move {
                let ask = user.request("agent.prompt", json!({"id":node["id"],"text":TEXT}));
                let receipt = async {
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    if n >= missing {
                        user.request(
                            "agent.signal",
                            json!({"id":node["id"],"attempt":node["attempt"],"payload":{"hook_event_name":"UserPromptSubmit","prompt":TEXT}}),
                        )
                        .await
                        .unwrap();
                    }
                };
                let (reply, ()) = tokio::join!(ask, receipt);
                reply
            })
        })
        .collect();
    let mut replies = Vec::new();
    for task in tasks {
        replies.push(task.await.unwrap());
    }
    let mut resends = Vec::new();
    for node in nodes.iter().take(missing) {
        let user = std::sync::Arc::clone(&run.user);
        let id = node["id"].clone();
        resends.push(tokio::spawn(async move {
            let _ = user
                .request("agent.prompt", json!({"id":id,"text":TEXT}))
                .await;
        }));
    }
    for resend in resends {
        resend.await.unwrap();
    }
    let mut counts = Vec::new();
    for node in &nodes {
        counts.push(written(&screen(&run, &node["terminal_id"]).await, TEXT));
    }
    (replies, counts)
}

#[tokio::test]
async fn fp11764a_twelve_prompts_with_late_receipts_are_each_accepted_once() {
    let (replies, counts) = fanout(0).await;
    for reply in &replies {
        let reply = reply.as_ref().expect("no -32006 for a late receipt");
        assert!(reply["waiting"].is_null(), "{reply}");
    }
    assert_eq!(counts, vec![1; AGENTS]);
}

#[tokio::test]
async fn fp11764a_three_missing_receipts_refuse_alone_with_the_typed_sentence() {
    let (replies, counts) = fanout(MISSING).await;
    for (n, reply) in replies.iter().enumerate() {
        if n < MISSING {
            let refused = reply.as_ref().unwrap_err();
            assert_eq!(refused.code, rpc::code::NOT_ACCEPTED, "{refused:?}");
            assert!(
                refused.message.contains("the text was typed"),
                "{refused:?}"
            );
        } else {
            assert!(reply.is_ok(), "{reply:?}");
        }
    }
    assert_eq!(counts, vec![1; AGENTS]);
}
