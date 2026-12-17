use std::time::Duration;

use contracts::Kind;
use rpc::code;
use serde_json::{Value, json};

use crate::common::{Fixture, status_of};
use crate::steer::{idle, paste, read, signal, steer, typed, until_typed};

const CONVERSATION: &str = "11111111-1111-4111-8111-111111111111";

#[tokio::test]
async fn rd10550d_a_prompt_to_a_done_agent_with_a_live_terminal_starts_a_turn() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    signal(&f, &id, "SessionEnd").await;
    f.until(|tree| status_of(tree, &id).kind == Kind::Done)
        .await;

    let call = steer(&f, &id, "review again");
    let text = paste("review again");
    assert_eq!(until_typed(&f, text.len()).await, text);
    signal(&f, &id, "UserPromptSubmit").await;
    assert_eq!(call.await.unwrap().unwrap(), Value::Null);
    assert_eq!(read(&typed(&f)), text);
}

#[tokio::test]
async fn rd10550d_a_resume_conflict_names_the_state_that_holds() {
    let f = Fixture::running("sleep 30");
    let live = f.spawn(None, None).await.unwrap();
    f.session_start(&live.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let err = f.resume(&live.id).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(err.message.contains("program is still running"), "{err}");

    let bare = f.spawn(None, None).await.unwrap();
    f.call("agent.stop", json!({"id": bare.id})).await.unwrap();
    let err = f.resume(&bare.id).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(err.message.contains("no saved conversation"), "{err}");
}
