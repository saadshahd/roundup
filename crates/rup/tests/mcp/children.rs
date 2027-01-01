use super::*;

async fn tree_without_drafts(user: &rpc::Client) -> Value {
    let mut tree = user.request("rail.tree", Value::Null).await.unwrap();
    for node in tree.as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("feedback_drafts");
    }
    tree
}

const DRAFT_EVENTS: u64 = 2;

async fn reports_on(user: &rpc::Client) {
    user.request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
}

async fn launched(path: &std::path::Path, count: usize) -> Vec<u8> {
    let lines = |bytes: &[u8]| {
        bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .count()
    };
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let launches = std::fs::read(path).unwrap_or_default();
            if lines(&launches) >= count {
                return launches;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("every spawn launched")
}

fn head_of(events: &Value) -> u64 {
    events["head"].as_u64().unwrap()
}

struct B53 {
    served: Served,
    user: rpc::Client,
    door: String,
    child: String,
    terminal: String,
}

async fn b53_fixture() -> B53 {
    b53_fixture_with(&[]).await
}

async fn b53_fixture_with(extra_env: &[(&str, &str)]) -> B53 {
    let served = Served::start(
        "#!/bin/sh\necho launch >> \"$CLAUDE_CONFIG_DIR/launches\"\nsleep 30\n",
        extra_env,
    )
    .await;
    let user = rpc::Client::connect(&served.socket()).await.unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let door = user
        .request(
            "rail.createWorkstream",
            json!({"name": "m", "parent": null}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let child = user
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": door}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = user.request("rail.tree", Value::Null).await.unwrap();
    let terminal = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == child.as_str())
        .and_then(|node| node["terminal_id"].as_str())
        .expect("the child has a Terminal")
        .to_owned();
    B53 {
        served,
        user,
        door,
        child,
        terminal,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn b11446_the_send_schema_makes_kind_optional() {
    let fx = b53_fixture().await;
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;

    let sent = shim
        .call("message_send", json!({"to": fx.child, "body": "hello"}))
        .await;

    assert_eq!(sent.is_error, Some(false), "{sent:?}");
    let listed = fx.user.request("message.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().last().unwrap()["kind"], "note");
}

#[tokio::test(flavor = "multi_thread")]
async fn b11635_a_reply_without_a_kind_is_a_note_over_the_mcp_transport() {
    let fx = b53_fixture().await;
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;
    let asker = rpc::Client::connect(&fx.served.socket()).await.unwrap();
    asker
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": fx.child}}),
        )
        .await
        .unwrap();
    let asked = asker
        .request(
            "message.send",
            json!({"to": fx.door, "kind": "question", "body": "q"}),
        )
        .await
        .unwrap();

    let sent = shim
        .call(
            "message_send",
            json!({"to": fx.child, "body": "a", "replyTo": asked["id"]}),
        )
        .await;

    assert_eq!(sent.is_error, Some(false), "{sent:?}");
    let listed = fx.user.request("message.list", json!({})).await.unwrap();
    let kinds: Vec<_> = listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["replyTo"] == asked["id"])
        .map(|message| &message["kind"])
        .collect();
    assert_eq!(kinds, ["note"], "{listed}");
}

#[tokio::test(flavor = "multi_thread")]
async fn b53_a_show_request_opens_the_terminal_and_reads_nothing() {
    let fx = b53_fixture().await;
    let mut events = rpc::Client::connect(&fx.served.socket()).await.unwrap();
    events
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;
    let before = fx.user.request("message.list", json!({})).await.unwrap();

    let shown = shim.call("terminal_show", json!({"id": fx.terminal})).await;

    assert_eq!(shown.is_error, Some(false), "{shown:?}");
    let seen = tokio::time::timeout(BOUND, async {
        while let Some(event) = events.next_event().await {
            if let contracts::EventData::TerminalShown(shown) = event.data {
                return shown.id;
            }
        }
        panic!("the connection closed before terminal.shown");
    })
    .await
    .expect("terminal.shown arrived");
    assert_eq!(seen, fx.terminal);
    assert_eq!(
        before,
        fx.user.request("message.list", json!({})).await.unwrap()
    );
    let screen = fx
        .user
        .request("terminal.screen", json!({"id": fx.terminal}))
        .await
        .unwrap();
    assert_eq!(screen["offset"], 0, "{screen}");
}

#[tokio::test(flavor = "multi_thread")]
async fn b53_show_of_an_unknown_id_is_not_found_and_absent_for_an_agent() {
    let fx = b53_fixture().await;
    let mut events = rpc::Client::connect(&fx.served.socket()).await.unwrap();
    events
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    let door = spawn_shim(&fx.served.socket(), &fx.door).await;

    let unknown = door.call("terminal_show", json!({"id": "99999"})).await;
    let agent = spawn_shim(&fx.served.socket(), &fx.child).await;
    let offered = agent.client.list_all_tools().await.unwrap();
    let call = agent
        .client
        .call_tool(
            CallToolRequestParams::new("terminal_show")
                .with_arguments(json!({"id": fx.terminal}).as_object().unwrap().clone()),
        )
        .await;

    assert_eq!(
        serde_json::from_str::<Value>(&error_text(&unknown)).unwrap()["code"],
        rpc::code::NOT_FOUND
    );
    assert!(offered.iter().all(|t| t.name != "terminal_show"));
    assert!(
        call.is_err() || call.unwrap().is_error == Some(true),
        "an Agent's terminal_show must fail"
    );
    let late = tokio::time::timeout(Duration::from_millis(500), async {
        while let Some(event) = events.next_event().await {
            if matches!(event.data, contracts::EventData::TerminalShown(_)) {
                return true;
            }
        }
        false
    })
    .await;
    assert!(
        late.is_err() || late == Ok(false),
        "terminal.shown was emitted"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u5531a_door_tool_round_trip_and_reopen() {
    let core_tmp = tempfile::tempdir().unwrap();
    std::fs::write(core_tmp.path().join("herdr-core-persist"), "").unwrap();
    let env = [("TMPDIR", core_tmp.path().to_str().unwrap())];
    let mut fx = b53_fixture_with(&env).await;
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;
    let before = fx.user.request("rail.tree", Value::Null).await.unwrap();
    let terminals = fx.user.request("terminal.list", Value::Null).await.unwrap();
    let original_terminal = terminals
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == fx.terminal)
        .unwrap()
        .clone();
    let tools = shim.client.list_all_tools().await.unwrap();
    let fixture_dir = fx.served.dir.path();
    let config_paths: Vec<_> = [&fx.door, &fx.child]
        .into_iter()
        .flat_map(|id| {
            ["settings.json", "brief.md", "mcp.json"]
                .into_iter()
                .map(move |suffix| {
                    fixture_dir
                        .join(".roundup/agents")
                        .join(format!("{id}.{suffix}"))
                })
        })
        .collect();
    let config_bytes: Vec<_> = config_paths
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    for visibility in ["internal", "internal", "shown"] {
        let result = shim
            .call(
                "agent_set_visibility",
                json!({"id":fx.child,"visibility":visibility}),
            )
            .await;
        assert_eq!(result.is_error, Some(false), "{result:?}");
        let node = text(&result);
        assert_eq!(node["visibility"], visibility);
        let tree = fx.user.request("rail.tree", Value::Null).await.unwrap();
        let original = before
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == fx.child)
            .unwrap();
        let current = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == fx.child)
            .unwrap();
        for key in ["id", "parent", "order", "attempt", "terminal_id"] {
            assert_eq!(original[key], current[key], "{key}");
        }
        assert_eq!(current["visibility"], visibility);
        assert_eq!(
            config_bytes,
            config_paths
                .iter()
                .map(|path| std::fs::read(path).unwrap())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            fx.user
                .request("terminal.screen", json!({"id":fx.terminal}))
                .await
                .unwrap()["offset"],
            0
        );
    }
    assert_eq!(
        serde_json::to_vec(&tools).unwrap(),
        serde_json::to_vec(&shim.client.list_all_tools().await.unwrap()).unwrap()
    );
    let result = shim
        .call(
            "agent_set_visibility",
            json!({"id":fx.child,"visibility":"internal"}),
        )
        .await;
    assert_eq!(result.is_error, Some(false));
    let launches = std::fs::read(fx.served.dir.path().join("launches")).unwrap();
    fx.user
        .request("agent.stop", json!({"id":fx.door}))
        .await
        .unwrap();
    drop(shim);
    fx.served.restart(&env).await;
    let reopened = rpc::Client::connect(&fx.served.socket()).await.unwrap();
    let tree = reopened.request("rail.tree", Value::Null).await.unwrap();
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == fx.child)
        .unwrap();
    assert_eq!(node["visibility"], "internal");
    let terminals = reopened
        .request("terminal.list", Value::Null)
        .await
        .unwrap();
    let terminal = terminals
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == node["terminal_id"])
        .expect("the same child still has its verified Terminal");
    assert!(original_terminal["incarnation"].is_string());
    assert!(original_terminal["program_pid"].is_number());
    assert_eq!(terminal["incarnation"], original_terminal["incarnation"]);
    assert_eq!(terminal["program_pid"], original_terminal["program_pid"]);
    assert_eq!(terminal["running"], true);
    let original = before
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == fx.child)
        .unwrap();
    for key in ["id", "parent", "order", "attempt"] {
        assert_eq!(node[key], original[key], "{key}");
    }
    assert_eq!(
        std::fs::read(fx.served.dir.path().join("launches")).unwrap(),
        launches
    );
    reopened
        .request("agent.stop", json!({"id":fx.child}))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn u5531a_visibility_authority_is_enforced_by_the_daemon() {
    let fx = b53_fixture().await;
    reports_on(&fx.user).await;
    let other = fx
        .user
        .request("rail.createWorkstream", json!({"name":"other"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let child_rpc = client_as(&fx.served.socket(), agent(&fx.child)).await;
    let nested = child_rpc
        .request(
            "agent.spawn",
            json!({"cwd":fx.served.dir.path(),"role":"job"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut touches = Vec::new();
    for id in [&fx.door, &fx.child, &nested, &other] {
        let item = format!("agent:{id}");
        let history = fx
            .user
            .request("provenance.history", json!({"item":item}))
            .await
            .unwrap();
        touches.push((item, history));
    }
    let before = tree_without_drafts(&fx.user).await;
    let launches = launched(&fx.served.dir.path().join("launches"), 3).await;
    let events = fx
        .user
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    for (actor, target) in [
        (&fx.door, &nested),
        (&fx.child, &fx.child),
        (&fx.door, &fx.door),
        (&other, &fx.child),
        (&fx.child, &fx.door),
    ] {
        let client = client_as(&fx.served.socket(), agent(actor)).await;
        let error = client
            .request(
                "agent.setVisibility",
                json!({"id":target,"visibility":"internal"}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, rpc::code::FORBIDDEN, "{error:?}");
        let error = client
            .request(
                "agent.setVisibility",
                json!({"id":"999999","visibility":"internal"}),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, rpc::code::NOT_FOUND);
    }
    assert_eq!(before, tree_without_drafts(&fx.user).await);

    let error = fx
        .user
        .request(
            "agent.setVisibility",
            json!({"id":fx.child,"visibility":"hidden"}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::INVALID_PARAMS);
    for (item, history) in touches {
        assert_eq!(
            history,
            fx.user
                .request("provenance.history", json!({"item":item}))
                .await
                .unwrap(),
            "refused calls write no Touch for {item}"
        );
    }
    assert_eq!(
        head_of(&events) + DRAFT_EVENTS * 10,
        head_of(
            &fx.user
                .request("events.subscribe", Value::Null)
                .await
                .unwrap()
        ),
        "refused calls emit no mutation events but AF9's"
    );
    assert_eq!(
        launches,
        std::fs::read(fx.served.dir.path().join("launches")).unwrap()
    );
    for actor in [Actor::user()] {
        let client = client_as(&fx.served.socket(), actor).await;
        assert_eq!(
            client
                .request(
                    "agent.setVisibility",
                    json!({"id":fx.child,"visibility":"internal"})
                )
                .await
                .unwrap()["visibility"],
            "internal"
        );
        assert_eq!(
            client
                .request(
                    "agent.setVisibility",
                    json!({"id":fx.door,"visibility":"internal"})
                )
                .await
                .unwrap_err()
                .code,
            rpc::code::FORBIDDEN
        );
    }
    let shim = spawn_shim(&fx.served.socket(), &fx.child).await;
    assert!(
        !shim
            .client
            .list_all_tools()
            .await
            .unwrap()
            .iter()
            .any(|t| t.name == "agent_set_visibility")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u5531a_spawn_visibility_is_atomic_and_defaults_shown() {
    let fx = b53_fixture().await;
    reports_on(&fx.user).await;
    let door = client_as(&fx.served.socket(), agent(&fx.door)).await;
    for (index, (input, expected)) in [
        (Value::Null, "shown"),
        (json!("shown"), "shown"),
        (json!("internal"), "internal"),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("helper-{index}");
        let mut args = json!({"cwd":fx.served.dir.path(),"name":name,"role":"job"});
        if !input.is_null() {
            args["visibility"] = input;
        }
        let node = door.request("agent.spawn", args).await.unwrap();
        assert_eq!(node["visibility"], expected);
        assert_eq!(node["parent"], fx.door);
        let tree = fx.user.request("rail.tree", Value::Null).await.unwrap();
        assert_eq!(
            tree.as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == node["id"])
                .unwrap()["visibility"],
            expected
        );
    }
    let child = client_as(&fx.served.socket(), agent(&fx.child)).await;
    let before = tree_without_drafts(&fx.user).await;
    let launches = std::fs::read(fx.served.dir.path().join("launches")).unwrap();
    let events = fx
        .user
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    assert_eq!(
        child
            .request(
                "agent.spawn",
                json!({"cwd":fx.served.dir.path(),"visibility":"internal","role":"job"})
            )
            .await
            .unwrap_err()
            .code,
        rpc::code::FORBIDDEN
    );
    assert_eq!(before, tree_without_drafts(&fx.user).await);
    assert_eq!(
        head_of(&events) + DRAFT_EVENTS,
        head_of(
            &fx.user
                .request("events.subscribe", Value::Null)
                .await
                .unwrap()
        )
    );
    assert_eq!(
        launches,
        std::fs::read(fx.served.dir.path().join("launches")).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u5531c_promotion_stays_shown_until_a_new_safe_door_choice() {
    let fx = b53_fixture().await;
    let door = client_as(&fx.served.socket(), agent(&fx.door)).await;
    let child = client_as(&fx.served.socket(), agent(&fx.child)).await;
    let choose = json!({"id":fx.child,"visibility":"internal"});
    for (payload, promoted) in [
        (
            json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"true"}}),
            true,
        ),
        (
            json!({"hook_event_name":"Stop","prompt_id":"turn","last_assistant_message":"All done"}),
            false,
        ),
        (json!({"hook_event_name":"Stop","prompt_id":"turn"}), false),
        (
            json!({"hook_event_name":"Stop","prompt_id":"turn","last_assistant_message":""}),
            false,
        ),
    ] {
        fx.user.request("agent.signal",json!({"id":fx.child,"attempt":"1","payload":{"hook_event_name":"UserPromptSubmit","prompt_id":"turn"}})).await.unwrap();
        door.request("agent.setVisibility", choose.clone())
            .await
            .unwrap();
        fx.user
            .request(
                "agent.signal",
                json!({"id":fx.child,"attempt":"1","payload":payload}),
            )
            .await
            .unwrap();
        let tree = fx.user.request("rail.tree", Value::Null).await.unwrap();
        assert_eq!(
            tree.as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == fx.child)
                .unwrap()["visibility"],
            if promoted { "shown" } else { "internal" }
        );
        if promoted {
            assert_eq!(
                door.request("agent.setVisibility", choose.clone())
                    .await
                    .unwrap_err()
                    .code,
                rpc::code::INVALID_PARAMS
            );
        }
        fx.user.request("agent.signal",json!({"id":fx.child,"attempt":"1","payload":{"hook_event_name":"UserPromptSubmit","prompt_id":"resumed"}})).await.unwrap();
        let tree = fx.user.request("rail.tree", Value::Null).await.unwrap();
        assert_eq!(
            tree.as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == fx.child)
                .unwrap()["visibility"],
            if promoted { "shown" } else { "internal" }
        );
    }
    let shown = |tree: &Value| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == fx.child)
            .unwrap()["visibility"]
            .clone()
    };
    door.request("agent.setVisibility", choose.clone())
        .await
        .unwrap();
    child
        .request(
            "message.send",
            json!({"to":fx.door,"kind":"question","body":"Which target?"}),
        )
        .await
        .unwrap();
    assert_eq!(
        shown(&fx.user.request("rail.tree", Value::Null).await.unwrap()),
        "internal"
    );
    child
        .request(
            "agent.setOrder",
            json!({"id":fx.child,"order":{"kind":"clarification","question":"Which release?"}}),
        )
        .await
        .unwrap();
    assert_eq!(
        door.request("agent.setVisibility", choose).await.unwrap()["visibility"],
        "internal"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn b11734_message_send_over_the_mcp_transport_says_to_pass_body() {
    let fx = b53_fixture().await;
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;

    let refused = shim
        .call("message_send", json!({"to": fx.child, "text": "hi"}))
        .await;

    assert_eq!(refused.is_error, Some(true));
    let text = refused.content[0].as_text().unwrap().text.clone();
    assert!(text.contains("missing field `body`"), "{text}");
    assert!(text.contains("-32602"), "{text}");
    assert!(text.contains("words go in `body`"), "{text}");
    let listed = fx.user.request("message.list", json!({})).await.unwrap();
    assert!(listed.as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn b13318_message_send_over_the_mcp_transport_says_to_pass_body_and_to() {
    let fx = b53_fixture().await;
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;

    let refused = shim
        .call(
            "message_send",
            json!({"Message": "hi", "Recipient": fx.child}),
        )
        .await;

    assert_eq!(refused.is_error, Some(true));
    let text = refused.content[0].as_text().unwrap().text.clone();
    assert!(text.contains("missing field `body`"), "{text}");
    assert!(text.contains("id in `to`"), "{text}");
    assert!(
        text.contains("`Message`") && text.contains("`Recipient`"),
        "{text}"
    );
    let listed = fx.user.request("message.list", json!({})).await.unwrap();
    assert!(listed.as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn pa42_the_mcp_tool_pad_read_error_names_the_agent() {
    let fx = b53_fixture().await;
    let name = "Fly Research: Orchestrators";
    let named = fx
        .user
        .request(
            "agent.spawn",
            json!({"name": name, "cwd": fx.served.dir.path(), "prompt": null, "parent": fx.door}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let shim = spawn_shim(&fx.served.socket(), &fx.door).await;
    let read = shim.call("pad_read", json!({ "name": name })).await;
    assert_eq!(read.is_error, Some(true));
    let raw = read.content[0].as_text().unwrap().text.as_str();
    assert!(
        raw.contains(&format!(
            "; {name} is the name of Agent {named}, not a Pad; an Agent is read with rail.tree and its Terminal with terminal_screen, and pad.create makes a Pad; this Project only"
        )),
        "{raw}"
    );
    let _ = shim.client.cancel().await;
}
