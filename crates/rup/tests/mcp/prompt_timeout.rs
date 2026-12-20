use super::*;

#[tokio::test]
async fn pq11081b_a_timed_out_agent_prompt_names_the_busy_daemon_and_message_list() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    std::fs::write(dir.path().join("hot-cpu"), "650").unwrap();
    let _requests = fake_daemon(
        &socket,
        &[
            "daemon.identify",
            "agent.channelUp",
            "rail.tree",
            "todo.list",
        ],
    );
    let shim = spawn_shim(&socket, "a1").await;

    let slow = shim
        .call("agent_prompt", json!({ "id": "a2", "text": "go" }))
        .await;

    let message = error_text(&slow);
    assert!(message.contains("Daemon is busy"), "{message}");
    assert!(message.contains("message_list"), "{message}");
    assert!(message.contains("650% CPU"), "{message}");
}
