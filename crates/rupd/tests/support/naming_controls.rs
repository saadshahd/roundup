use super::*;

impl Run {
    async fn message_count(&self) -> usize {
        let messages = self
            .user
            .request("message.list", json!({"to":self.child}))
            .await
            .unwrap();
        messages.as_array().unwrap().len()
    }

    async fn assert_rename_makes_no_message(&self, name: &str, rename: impl AsyncFnOnce()) {
        let (messages, entries) = (self.message_count().await, self.entries());
        rename().await;
        let context = self
            .user
            .request("agent.context", json!({"id":self.child}))
            .await
            .unwrap();
        assert_eq!(context["self"]["name"], name);
        assert_eq!(self.message_count().await, messages);
        assert_eq!(self.entries(), entries);
    }
}

#[tokio::test]
async fn un1b_a_rename_makes_no_message() {
    for scout in [false, true] {
        let run = Run::start_case(1, scout).await;
        run.assert_rename_makes_no_message("sad-2", async || {
            run.user
                .request("rail.rename", json!({"id":run.child,"name":"sad-2"}))
                .await
                .unwrap();
        })
        .await;
    }
    let mut run = Run::open(1, false).await;
    let node = run
        .user
        .request("agent.spawn", json!({"cwd":run.dir.path()}))
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().into();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    run.ready().await;
    run.assert_rename_makes_no_message("Sad", async || {
        run.signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"sad"}))
            .await;
    })
    .await;
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":run.child}}),
        )
        .await
        .unwrap();
    run.assert_rename_makes_no_message("sad-3", async || {
        caller
            .request("rail.rename", json!({"id":run.child,"name":"sad-3"}))
            .await
            .unwrap();
    })
    .await;
    let workstream = run
        .user
        .request("rail.createWorkstream", json!({"name":"sad","parent":null,"order":{"kind":"work","ask":"Wait for updates","limits":[]}}))
        .await
        .unwrap();
    let door = run
        .user
        .request("rail.startDoor", json!({"id":workstream["id"]}))
        .await
        .unwrap();
    run.child = door["id"].as_str().unwrap().into();
    run.terminal = door["terminal_id"].clone();
    run.attempt = door["attempt"].clone();
    run.ready().await;
    run.assert_rename_makes_no_message("sad-5", async || {
        for (id, name) in [(&workstream["id"], "sad-4"), (&door["id"], "sad-5")] {
            run.user
                .request("rail.rename", json!({"id":id,"name":name}))
                .await
                .unwrap();
        }
    })
    .await;
}

#[tokio::test]
async fn a4688a_prompt_while_off_produces_no_rename_note_or_delayed_rename() {
    let mut run = Run::open(1, false).await;
    let node = run
        .user
        .request("agent.spawn", json!({"cwd":run.dir.path()}))
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().into();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    run.ready().await;
    run.user
        .request(
            "daemon.setNaming",
            json!({"automaticRenaming":false,"namingGuide":"Use role-verb-object"}),
        )
        .await
        .unwrap();
    run.signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"Fix the refresh race"}))
        .await;
    run.user
        .request(
            "daemon.setNaming",
            json!({"automaticRenaming":true,"namingGuide":"Use role-verb-object"}),
        )
        .await
        .unwrap();
    run.signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"Now write the docs"}))
        .await;
    let context = run
        .user
        .request("agent.context", json!({"id":run.child}))
        .await
        .unwrap();
    assert_eq!(context["self"]["name"], node["name"]);
    let messages = run
        .user
        .request("message.list", json!({"to":run.child}))
        .await
        .unwrap();
    assert!(messages.as_array().unwrap().is_empty(), "{messages}");
    assert!(run.entries().is_empty());
}

#[tokio::test]
async fn a4688a_persisted_off_governs_the_first_prompt_after_daemon_restart() {
    let mut run = Run::start().await;
    run.user
        .request(
            "daemon.setNaming",
            json!({"automaticRenaming":false,"namingGuide":"Use role-verb-object"}),
        )
        .await
        .unwrap();
    run.restart().await;
    let node = run
        .user
        .request("agent.spawn", json!({"cwd":run.dir.path()}))
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().into();
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    run.ready().await;
    run.signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"Fix the refresh race"}))
        .await;
    let context = run
        .user
        .request("agent.context", json!({"id":run.child}))
        .await
        .unwrap();
    assert_eq!(context["self"]["name"], node["name"]);
}

#[tokio::test]
async fn a4688a_a_vendor_process_cannot_claim_the_users_naming_authority() {
    let mut run = Run::open(1, false).await;
    let probe = r#"
conn = socket.socket(socket.AF_UNIX)
conn.connect(os.environ['RUPD_SOCKET'])
conn.sendall((json.dumps({'id':4688,'method':'daemon.setNaming','params':{'automaticRenaming':False,'namingGuide':'Replace names'}}) + '\n').encode())
reply = json.loads(conn.makefile().readline())
json.dump(reply, open(here + '/naming-refusal.json', 'w'))
conn.close()
"#;
    std::fs::write(
        run.dir.path().join("claude"),
        FAKE.replace(
            "print('READY', flush=True)",
            &format!("{probe}\nprint('READY', flush=True)"),
        ),
    )
    .unwrap();
    run.spawn().await;
    let reply: Value =
        serde_json::from_slice(&std::fs::read(run.dir.path().join("naming-refusal.json")).unwrap())
            .unwrap();
    assert_eq!(reply["error"]["code"], rpc::code::FORBIDDEN);
    let saved = run
        .user
        .request("daemon.getNaming", Value::Null)
        .await
        .unwrap();
    assert_eq!(saved["automaticRenaming"], true);
}
