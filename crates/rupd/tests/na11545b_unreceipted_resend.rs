use crate::{child_run, idle, rupd_harness};
use idle::idle;
use serde_json::json;

fn written(screen: &str, text: &str) -> usize {
    let bytes: Vec<u8> = screen
        .split("BYTE:")
        .skip(1)
        .filter_map(|chunk| u8::from_str_radix(chunk.get(..2)?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).matches(text).count()
}

#[tokio::test]
async fn na11545b_na11693b_a_refused_prompt_carries_the_last_lines_and_its_resend_writes_once() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("steer-bound-ms"), "300").unwrap();
        std::fs::write(project.join("receipt-bound-ms"), "4000").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    let prompt = |text: &str| {
        run.user
            .request("agent.prompt", json!({"id":run.child,"text":text}))
    };
    let refused = prompt("the answer").await.unwrap_err();
    assert_eq!(refused.code, rpc::code::NOT_ACCEPTED, "{refused:?}");
    assert!(
        refused.message.contains("the text was typed"),
        "{refused:?}"
    );
    let (_, lines) = refused
        .message
        .split_once("last Terminal lines:\n")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert!(lines.contains("BYTE:0d"), "{refused:?}");
    let again = prompt("the answer").await.unwrap();
    assert_eq!(again["waiting"], true, "{again}");
    let held = run
        .user
        .request("message.list", json!({"to": run.child}))
        .await
        .unwrap();
    let held: Vec<_> = held
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"] == "the answer")
        .collect();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0]["id"], again["message"]);
    assert_eq!(written(&run.recorded_input().await, "the answer"), 1);
    let other = prompt("another answer").await.unwrap_err();
    assert_eq!(other.code, rpc::code::NOT_ACCEPTED, "{other:?}");
    assert_eq!(written(&run.recorded_input().await, "another answer"), 1);
    run.finish().await;
}
