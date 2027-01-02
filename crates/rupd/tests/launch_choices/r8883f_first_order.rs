use super::*;

#[tokio::test]
async fn r8883f_a_stopped_workstream_starts_again_with_the_order_no_program_took() {
    use std::os::unix::fs::PermissionsExt;
    let run = Run::start().await;
    let [codex, argv, ended] = ["codex", "argv", "ended"].map(|name| run.dir.path().join(name));
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> {}\nuntil [ -e {} ]; do sleep 0.1; done\nprintf '\\033]7501;state=idle\\033\\\\'\nsleep 30\n",
        argv.display(),
        ended.display()
    );
    std::fs::write(&codex, script).unwrap();
    std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
    let id = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap()["id"]
        .clone();
    let started = async |count: usize| {
        until(Duration::from_secs(15), "a start of Codex", || {
            let starts = std::fs::read_to_string(&argv).unwrap_or_default();
            (starts.matches("port the parser").count() == count).then_some(())
        })
        .await;
    };
    let given = run.user.request(
        "rail.startDoor",
        json!({"id":id,"engine":"codex","prompt":"port the parser"}),
    );
    tokio::select! {
        answer = given => panic!("answered before the program took it: {answer:?}"),
        () = started(1) => {}
    }
    run.user
        .request("agent.stop", json!({"id":id}))
        .await
        .unwrap();
    let node = run
        .user
        .request("rail.startDoor", json!({"id":id}))
        .await
        .unwrap();
    started(2).await;

    let kept = async || {
        let kept = run.user.request("agent.spawnPrompt", json!({"id":id}));
        kept.await.unwrap()["prompt"].clone()
    };
    let recorded = include_str!("../../../agents/src/codex/recorded/user_prompt_submit.json");
    let seen: Value = serde_json::from_str(recorded).unwrap();
    run.user
        .request(
            "agent.signal",
            json!({"id":id,"attempt":node["attempt"],"payload":agents::cut_payload(&seen)}),
        )
        .await
        .unwrap();
    assert_eq!(kept().await, "port the parser");
    std::fs::write(&ended, "").unwrap();
    until_async(
        Duration::from_secs(15),
        "the end of the order's turn",
        async || kept().await.is_null().then_some(()),
    )
    .await;
}
