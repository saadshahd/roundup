use super::*;

#[path = "../e2e/daemon.rs"]
#[allow(dead_code)]
mod daemon;

#[tokio::test]
async fn m9949_a_shim_on_the_old_socket_reaches_the_new_daemon() {
    let logs = tempfile::tempdir().unwrap();
    let launches = logs.path().join("launches");
    let fake = [
        (daemon::CORE_PERSIST, ""),
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
    ];
    let mut project = daemon::start(&fake);
    let c = project.client().await;
    let mut events = project.subscribed().await;
    let agent = project.spawn_agent(&c).await;
    daemon::wait_until_idle(
        &mut events,
        std::slice::from_ref(&agent.id),
        std::time::Instant::now() + Duration::from_secs(30),
    )
    .await
    .unwrap();
    let first = project.socket().to_owned();
    drop(c);
    let (_, mcp) = daemon::launched_files(&launches).remove(0);
    let config = &mcp["mcpServers"]["roundup"];
    let mut command = tokio::process::Command::new(config["command"].as_str().unwrap());
    command
        .args(
            config["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap()),
        )
        .envs(
            config["env"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(key, value)| (key, value.as_str().unwrap())),
        )
        .env("RUPD_SOCKET", &first)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().unwrap();
    let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let client = tokio::time::timeout(BOUND, ().serve(transport))
        .await
        .unwrap()
        .unwrap();
    let shim = Shim { client, child };

    for name in ["second.sock", "third.sock"] {
        let mut reopened = fake.to_vec();
        let socket = logs.path().join(name);
        reopened.push(("RUPD_SOCKET", socket.to_str().unwrap()));
        project.restart(&reopened);
    }

    let result = shim.call("agent_context", json!({})).await;
    assert_ne!(result.is_error, Some(true), "{result:?}");
    assert_eq!(text(&result)["self"]["id"], agent.id.as_str());
}
