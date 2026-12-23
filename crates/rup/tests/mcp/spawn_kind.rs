use super::*;

#[tokio::test]
async fn sok1_the_spawn_tool_describes_order_kind() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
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
    let tools = shim.client.list_all_tools().await.unwrap();
    let spawn = tools
        .iter()
        .find(|tool| tool.name == "agent_spawn")
        .unwrap();
    let description = spawn.description.clone().unwrap_or_default();
    assert!(description.contains("`kind`"), "{description}");
}
