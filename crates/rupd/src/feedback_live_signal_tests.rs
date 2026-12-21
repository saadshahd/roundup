use super::*;

#[tokio::test]
async fn af21_a_not_found_signal_for_a_live_agent_still_records() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let signal = json!({"id": id, "attempt": "1", "payload": {"hook_event_name": "Stop"}});
    let reply = fail(&s, agent_actor(&id), "agent.signal", signal.clone()).await;
    assert_eq!(reply["error"]["code"], code::NOT_FOUND);
    let drafted = drafts(&s).await;
    assert_eq!(drafted.len(), 1);
    let calls = drafted[0]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["agent"], id);
    assert_eq!(calls[0]["input"], signal.to_string());
    assert!(calls[0]["time"].as_u64().unwrap() > 0);
}
