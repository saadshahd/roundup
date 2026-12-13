use std::time::Duration;

use contracts::Kind;
use serde_json::{Value, json};

use crate::common::{Fixture, status_of};
use crate::steer::{BOUND, idle, paste, read, signal, steer, typed, until_typed};

async fn hook(f: &Fixture, id: &str, payload: Value) {
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": payload}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn ny3_agent_prompt_answers_a_stop_that_asked_in_text() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    signal(&f, &id, "UserPromptSubmit").await;
    hook(
        &f,
        &id,
        json!({"hook_event_name": "Stop", "last_assistant_message": "Should I ship it?"}),
    )
    .await;
    f.until(|tree| status_of(tree, &id).kind == Kind::NeedsYou)
        .await;
    let call = steer(&f, &id, "yes");
    let text = paste("yes");
    assert_eq!(until_typed(&f, text.len()).await, text);
    signal(&f, &id, "UserPromptSubmit").await;
    assert_eq!(call.await.unwrap().unwrap(), Value::Null);
}

#[tokio::test]
async fn ny3_agent_prompt_still_refuses_a_native_dialog() {
    let (f, id) = idle(BOUND).await;
    hook(
        &f,
        &id,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash"}),
    )
    .await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    let err = f
        .call("agent.prompt", json!({"id": id, "text": "go"}))
        .await
        .unwrap_err();
    assert!(
        err.message.contains("NeedsYou") || err.message.contains("needs-you"),
        "{err}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(read(&typed(&f)), "");
}
