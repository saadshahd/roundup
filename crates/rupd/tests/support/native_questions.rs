use super::*;

#[path = "interrupt_wait.rs"]
mod interrupt_wait;

struct Peer {
    id: String,
    terminal: Value,
    attempt: Value,
    dir: PathBuf,
    client: Client,
}

impl Peer {
    fn entries(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.dir.join("received.jsonl")).unwrap_or_default();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn typed(&self) -> usize {
        std::fs::metadata(self.dir.join("typed.bin")).map_or(0, |m| m.len() as usize)
    }

    async fn record(&self, run: &Run, id: u32) {
        use std::io::Write;
        let transcript = self.dir.join("transcript.jsonl");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&transcript)
            .unwrap();
        writeln!(
            file,
            "{}",
            json!({"type":"user","origin":{"kind":"peer","from":format!("uds:/rup/{}", contracts::Actor::daemon().id),"msg_id":format!("00000000-0000-4000-8000-{id:012x}")}})
        )
        .unwrap();
        run.user
            .request(
                "agent.signal",
                json!({"id":self.id,"attempt":self.attempt,"payload":{
                    "hook_event_name":"PostToolUse","tool_name":"Bash","transcript_path":transcript}}),
            )
            .await
            .unwrap();
    }
}

async fn peer(run: &Run, name: &str) -> Peer {
    let node = run
        .user
        .request("agent.spawn", json!({"name":name,"cwd":run.dir.path()}))
        .await
        .unwrap();
    ready_peer(run, node).await
}

async fn ready_peer(run: &Run, node: Value) -> Peer {
    let id = node["id"].as_str().unwrap().to_owned();
    let dir = run.dir.path().join(&id);
    until_async(BOUND, "the fake claude is ready", async || {
        let screen = run
            .user
            .request("terminal.read", json!({"id":node["terminal_id"],"after":0}))
            .await
            .unwrap();
        screen["text"]
            .as_str()
            .unwrap()
            .contains("READY")
            .then_some(())
    })
    .await;
    rupd_harness::spool_drained(run.dir.path()).await;
    for event in ["UserPromptSubmit", "Stop"] {
        run.user.request("agent.signal", json!({"id":id,"attempt":node["attempt"],"payload":{"hook_event_name":event,"prompt":"Wait for questions"}})).await.unwrap();
    }
    let client = Client::connect(&run.daemon.socket).await.unwrap();
    client
        .request("daemon.identify", json!({"actor":{"kind":"agent","id":id}}))
        .await
        .unwrap();
    client
        .request("agent.channelUp", json!({"id":id}))
        .await
        .unwrap();
    Peer {
        id,
        terminal: node["terminal_id"].clone(),
        attempt: node["attempt"].clone(),
        dir,
        client,
    }
}

#[tokio::test]
async fn a3564c_two_agents_exchange_a_question_and_reply_without_a_view() {
    let mut run = Run::open(1, false).await;
    std::fs::write(run.dir.path().join("per-agent"), "").unwrap();
    let asker = peer(&run, "asker").await;
    let answerer = peer(&run, "answerer").await;
    let settled = (asker.typed(), answerer.typed());
    let _ = run.seen().await;

    let question = "Which branch holds the fix?";
    let sent = asker
        .client
        .request(
            "message.send",
            json!({"to":answerer.id,"kind":"question","body":question}),
        )
        .await
        .unwrap();
    let asked = u32::try_from(sent["id"].as_u64().unwrap()).unwrap();
    until_async(BOUND, "the question entry", async || {
        (!answerer.entries().is_empty()).then_some(())
    })
    .await;
    let content = answerer.entries()[0]["message"]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        content.contains(&format!(
            "[question #{asked} — answer with replyTo: {asked}] {question}\n"
        )),
        "{content}"
    );
    assert!(content.contains("from-name=\"asker\""), "{content}");
    answerer.record(&run, asked).await;
    until_async(BOUND, "the question receipt", async || {
        (run.status(asked).await.0 == "delivered").then_some(())
    })
    .await;

    let reply = "The fix is on release-2.";
    let sent = answerer
        .client
        .request(
            "message.send",
            json!({"to":asker.id,"kind":"note","body":reply,"replyTo":asked}),
        )
        .await
        .unwrap();
    let replied = u32::try_from(sent["id"].as_u64().unwrap()).unwrap();
    until_async(BOUND, "the reply entry", async || {
        (!asker.entries().is_empty()).then_some(())
    })
    .await;
    let content = asker.entries()[0]["message"]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        content.contains(&format!(
            "from-name=\"answerer\" from-mode=\"default\">\n{reply}\n"
        )),
        "{content}"
    );
    asker.record(&run, replied).await;
    until_async(BOUND, "the reply receipt", async || {
        (run.status(replied).await.0 == "delivered").then_some(())
    })
    .await;

    for peer in [&asker, &answerer] {
        for _ in 0..3 {
            for event in ["PreToolUse", "Stop"] {
                run.user
                    .request(
                        "agent.signal",
                        json!({"id":peer.id,"attempt":peer.attempt,"payload":{"hook_event_name":event,"tool_name":"Bash"}}),
                    )
                    .await
                    .unwrap();
            }
        }
    }
    let all = run.user.request("message.list", json!({})).await.unwrap();
    let all = all.as_array().unwrap();
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(all[0]["id"], asked);
    assert_eq!(all[0]["from"]["id"], asker.id.as_str());
    assert_eq!(all[0]["to"], answerer.id.as_str());
    assert_eq!(all[0]["kind"], "question");
    assert_eq!(all[0]["body"], question);
    assert_eq!(all[1]["id"], replied);
    assert_eq!(all[1]["from"]["id"], answerer.id.as_str());
    assert_eq!(all[1]["to"], asker.id.as_str());
    assert_eq!(all[1]["replyTo"], asked);
    assert_eq!(all[1]["status"], "delivered");
    assert_eq!(asker.entries().len(), 1);
    assert_eq!(answerer.entries().len(), 1);
    assert_eq!(
        (asker.typed(), answerer.typed()),
        settled,
        "a Terminal was typed into"
    );
    assert_eq!(run.seen().await, [asked, replied]);
}

impl Peer {
    async fn prompts(&self, run: &Run, tool: &str) {
        run.user
            .request(
                "agent.signal",
                json!({"id":self.id,"attempt":self.attempt,"payload":{
                    "hook_event_name":"PermissionRequest","tool_name":tool}}),
            )
            .await
            .unwrap();
    }

    async fn write(&self, client: &Client, bytes: &str) -> Result<Value, rpc::RpcError> {
        use base64::Engine;
        client
            .request(
                "terminal.write",
                json!({"id":self.terminal,"data":base64::engine::general_purpose::STANDARD.encode(bytes)}),
            )
            .await
    }
}

async fn waiting_peer(tool: &str) -> (Run, Peer, usize) {
    let run = Run::open(1, false).await;
    std::fs::write(run.dir.path().join("per-agent"), "").unwrap();
    let peer = peer(&run, "waiter").await;
    let settled = peer.typed();
    peer.prompts(&run, tool).await;
    until_async(BOUND, "the Agent needs the user", async || {
        let node = run.user.request("rail.tree", json!({})).await.unwrap();
        node.as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == peer.id.as_str() && n["status"]["kind"] == "needs-you")
            .then_some(())
    })
    .await;
    (run, peer, settled)
}

#[tokio::test]
async fn a3564a_native_question_uses_only_the_requesting_terminal() {
    native_question_answer(false).await;
}

#[tokio::test]
async fn u5501_quiet_keeps_native_attention_answerable() {
    native_question_answer(true).await;
}

async fn native_question_answer(quiet: bool) {
    let (run, peer, typed) = waiting_peer("AskUserQuestion").await;
    if quiet {
        let ping = run.user.request("daemon.ping", json!({})).await.unwrap();
        run.user
            .request(
                "rail.setAlertLevel",
                json!({"project":ping["project"], "id":peer.id, "level":"quiet"}),
            )
            .await
            .unwrap();
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        let agent = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == peer.id.as_str())
            .unwrap();
        assert_eq!(agent["alert_level"], "quiet");
        assert_eq!(agent["status"]["kind"], "needs-you");
    }
    assert_eq!(
        peer.typed(),
        typed,
        "roundup typed into the asking Terminal"
    );
    assert!(
        run.user
            .request("message.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty(),
        "a question record or Message exists"
    );
    peer.write(&run.user, "1").await.unwrap();
    until_async(BOUND, "the answer reaches the Terminal", async || {
        (peer.typed() > typed).then_some(())
    })
    .await;
    run.user
        .request(
            "agent.signal",
            json!({"id":peer.id,"attempt":peer.attempt,"payload":{"hook_event_name":"PostToolUse","tool_name":"AskUserQuestion"}}),
        )
        .await
        .unwrap();
    until_async(BOUND, "the Agent works again", async || {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == peer.id.as_str() && n["status"]["kind"] != "needs-you")
            .then_some(())
    })
    .await;
}

#[tokio::test]
async fn a3564a_native_prompt_accepts_only_user_input() {
    let (run, peer, typed) = waiting_peer("Bash").await;
    let refused = peer.write(&peer.client, "y\n").await.unwrap_err();
    assert_eq!(refused.code, rpc::code::FORBIDDEN, "{refused:?}");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(peer.typed(), typed, "an Agent's bytes reached the prompt");
    peer.write(&run.user, "y").await.unwrap();
    until_async(BOUND, "the user's input reaches it", async || {
        (peer.typed() > typed).then_some(())
    })
    .await;
}

async fn family() -> (Run, Peer, Peer) {
    let run = Run::open(1, false).await;
    std::fs::write(run.dir.path().join("per-agent"), "").unwrap();
    let group = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"lead","parent":null}),
        )
        .await
        .unwrap();
    let node = run
        .user
        .request("rail.startDoor", json!({"id":group["id"]}))
        .await
        .unwrap();
    let lead = ready_peer(&run, node).await;
    let node = lead
        .client
        .request(
            "agent.spawn",
            json!({"name":"builder","cwd":run.dir.path(),"role":"job"}),
        )
        .await
        .unwrap();
    let child = ready_peer(&run, node).await;
    let context = child
        .client
        .request("agent.context", json!({"id":child.id}))
        .await
        .unwrap();
    assert_eq!(context["ask"]["to"], lead.id);
    (run, lead, child)
}

async fn signal(run: &Run, peer: &Peer, payload: Value) {
    run.user
        .request(
            "agent.signal",
            json!({"id":peer.id,"attempt":peer.attempt,"payload":payload}),
        )
        .await
        .unwrap();
}

async fn receive(run: &Run, peer: &Peer, id: u32) -> String {
    let content = until_async(BOUND, "inbox Message", async || {
        signal(run, peer, json!({"hook_event_name":"Stop"})).await;
        peer.entries().into_iter().find(|e| {
            e["msg_id"] == format!("00000000-0000-4000-8000-{id:012x}")
                || e["message"]["content"]
                    .as_str()
                    .is_some_and(|s| s.contains(&format!("replyTo: {id}")))
        })
    })
    .await;
    peer.record(run, id).await;
    until_async(BOUND, "inbox receipt", async || {
        (run.status(id).await.0 == "delivered").then_some(())
    })
    .await;
    content["message"]["content"].as_str().unwrap().to_owned()
}

async fn native_requests(run: &mut Run, lead: &Peer, child: &Peer) -> usize {
    let mut count = 0;
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(300), run.watcher.next_event()).await
    {
        if let EventData::AgentStatus(status) = event.data
            && status.status.kind == contracts::Kind::NeedsYou
        {
            assert!(
                status.id != child.id
                    || agents::stop_asks(status.status.kind, &status.status.label),
                "child opened a native question"
            );
            if status.id == lead.id {
                count += 1;
            }
        }
    }
    count
}

async fn choice(owner: bool) {
    let (mut run, lead, child) = family().await;
    let typed = (lead.typed(), child.typed());
    signal(
        &run,
        &child,
        json!({"hook_event_name":"PreToolUse","tool_name":"message_send"}),
    )
    .await;
    let question = "Should I publish three pages or five?";
    let sent = child
        .client
        .request(
            "message.send",
            json!({"to":lead.id,"kind":"question","body":question}),
        )
        .await
        .unwrap();
    let asked = u32::try_from(sent["id"].as_u64().unwrap()).unwrap();
    let content = receive(&run, &lead, asked).await;
    assert!(
        content.contains(question) && content.contains("from-name=\"builder\""),
        "{content}"
    );
    if owner {
        lead.prompts(&run, "AskUserQuestion").await;
        assert_eq!(
            lead.write(&child.client, "5").await.unwrap_err().code,
            rpc::code::FORBIDDEN
        );
        lead.write(&run.user, "5").await.unwrap();
        until_async(BOUND, "owner answer only in lead", async || {
            (lead.typed() == typed.0 + 1).then_some(())
        })
        .await;
        signal(
            &run,
            &lead,
            json!({"hook_event_name":"PostToolUse","tool_name":"AskUserQuestion"}),
        )
        .await;
    }
    signal(
        &run,
        &child,
        json!({"hook_event_name":"Stop","last_assistant_message":question}),
    )
    .await;
    let answer = "Publish five pages.";
    let sent = lead
        .client
        .request(
            "message.send",
            json!({"to":child.id,"kind":"note","body":answer,"replyTo":asked}),
        )
        .await
        .unwrap();
    let replied = u32::try_from(sent["id"].as_u64().unwrap()).unwrap();
    let content = receive(&run, &child, replied).await;
    assert!(
        content.contains(answer) && content.contains("from-name=\"lead\""),
        "{content}"
    );
    let message = run
        .user
        .request("message.get", json!({"id":replied}))
        .await
        .unwrap();
    assert_eq!(message["replyTo"], asked);
    for (peer, id) in [(&lead, asked), (&child, replied)] {
        let taken = std::fs::read_to_string(peer.dir.join("taken.jsonl")).unwrap();
        let count = taken
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|entry| entry["msg_id"] == format!("00000000-0000-4000-8000-{id:012x}"))
            .count();
        assert_eq!(count, 1, "the vendor consumed a Message twice");
    }
    assert_eq!(
        child.typed(),
        typed.1,
        "answer bytes reached child Terminal"
    );
    assert_eq!(lead.typed(), typed.0 + usize::from(owner));
    assert_eq!(
        native_requests(&mut run, &lead, &child).await,
        usize::from(owner)
    );
    let messages = run.user.request("message.list", json!({})).await.unwrap();
    assert!(
        !messages.as_array().unwrap().iter().any(|m| m["body"]
            .as_str()
            .is_some_and(|s| s.contains("builder is idle\n  last: Should I publish"))),
        "explicit question repeated as fallback: {messages}"
    );
    child
        .client
        .request("todo.create", json!({"title":"Publish five pages"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn a5482a_child_question_gets_a_lead_reply_and_continues() {
    choice(false).await;
}

#[tokio::test]
async fn a5482b_owner_answers_only_in_the_leads_terminal() {
    choice(true).await;
}

#[tokio::test]
async fn a5482c_plain_text_question_reaches_the_lead_and_gets_an_inbox_answer() {
    for text in [
        "Should I publish three pages or five".to_owned(),
        format!(
            "{}\nThe choice beyond the excerpt is seven pages",
            "Should I publish these pages ".repeat(8)
        ),
        "Publishing is complete".to_owned(),
    ] {
        let (mut run, lead, child) = family().await;
        let typed = (lead.typed(), child.typed());
        std::fs::write(child.dir.join("final-reply.txt"), &text).unwrap();
        run.user
            .request(
                "message.send",
                json!({"to":child.id,"kind":"note","body":format!("Complete turn: {text}")}),
            )
            .await
            .unwrap();
        let marker = format!("last: {}", &text[..text.len().min(40)]);
        let entry = until_async(BOUND, "final text Digest", async || {
            run.user
                .request(
                    "message.send",
                    json!({"to":lead.id,"kind":"note","body":"release the Digest"}),
                )
                .await
                .unwrap();
            signal(&run, &lead, json!({"hook_event_name":"Stop"})).await;
            lead.entries().into_iter().find(|e| {
                e["message"]["content"]
                    .as_str()
                    .is_some_and(|s| s.contains(&marker))
            })
        })
        .await;
        let id = u32::from_str_radix(&entry["msg_id"].as_str().unwrap()[24..], 16).unwrap();
        let sent = run
            .user
            .request("message.list", json!({"to":lead.id}))
            .await
            .unwrap();
        let digest = sent
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == id)
            .unwrap();
        assert_eq!(digest["kind"], "note");
        let body = digest["body"].as_str().unwrap();
        let status = if text == "Publishing is complete" {
            "builder is idle"
        } else {
            "builder is needs-you"
        };
        let delivered = receive(&run, &lead, id).await;
        assert!(delivered.contains(status), "{delivered}");
        assert!(body.contains(status), "{body}");
        if text.contains('\n') {
            assert!(body.contains("[cut]"), "{body}");
            let read = lead
                .client
                .request("terminal.read", json!({"id":child.terminal,"after":0}))
                .await
                .unwrap();
            assert!(
                read["text"]
                    .as_str()
                    .unwrap()
                    .contains("The choice beyond the excerpt is seven pages")
            );
        } else {
            assert!(body.contains(&text));
        }
        let before = run
            .user
            .request("message.list", json!({"to":lead.id}))
            .await
            .unwrap();
        signal(
            &run,
            &child,
            json!({"hook_event_name":"Stop","last_assistant_message":text}),
        )
        .await;
        let after = run
            .user
            .request("message.list", json!({"to":lead.id}))
            .await
            .unwrap();
        assert_eq!(before, after, "replayed completion duplicated fallback");
        if text != "Publishing is complete" {
            let reply = lead
                .client
                .request(
                    "message.send",
                    json!({"to":child.id,"kind":"note","body":format!("Proceed with this choice: {text}")}),
                )
                .await
                .unwrap();
            let id = u32::try_from(reply["id"].as_u64().unwrap()).unwrap();
            receive(&run, &child, id).await;
            assert!(reply["replyTo"].is_null());
        }
        signal(&run, &lead, json!({"hook_event_name":"Stop"})).await;
        assert_eq!((lead.typed(), child.typed()), typed);
        assert_eq!(native_requests(&mut run, &lead, &child).await, 0);
        child
            .client
            .request("todo.create", json!({"title":"Continue publishing"}))
            .await
            .unwrap();
    }
}

impl Peer {
    async fn signal(&self, run: &Run, payload: Value) {
        run.user
            .request(
                "agent.signal",
                json!({"id":self.id,"attempt":self.attempt,"payload":payload}),
            )
            .await
            .unwrap();
    }

    async fn rail_kind(&self, run: &Run) -> String {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == self.id.as_str())
            .unwrap()["status"]["kind"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

#[tokio::test]
async fn u8030b_an_agent_with_an_open_question_that_receives_a_message_stays_needs_you_in_every_reader()
 {
    let (run, lead, child) = family().await;
    child.prompts(&run, "AskUserQuestion").await;
    until_async(BOUND, "the Door is told", async || {
        lead.entries()
            .iter()
            .any(|e| {
                e["message"]["content"]
                    .as_str()
                    .is_some_and(|s| s.contains("needs-you"))
            })
            .then_some(())
    })
    .await;
    let sent = run
        .user
        .request(
            "message.send",
            json!({"to":child.id,"kind":"note","body":"Any news?"}),
        )
        .await
        .unwrap();
    let id = u32::try_from(sent["id"].as_u64().unwrap()).unwrap();
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(run.status(id).await.0, "pending");
    let readers = async || {
        let digest = lead
            .client
            .request("agent.digest", json!({"id":lead.id}))
            .await
            .unwrap();
        let entry = digest["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "builder")
            .unwrap()
            .clone();
        let notes: Vec<String> = lead
            .entries()
            .iter()
            .filter_map(|e| e["message"]["content"].as_str().map(str::to_owned))
            .collect();
        (
            child.rail_kind(&run).await,
            entry["kind"].as_str().unwrap().to_owned(),
            notes,
        )
    };
    let (rail, digest, notes) = readers().await;
    assert_eq!(
        (rail.as_str(), digest.as_str()),
        ("needs-you", "needs-you"),
        "{notes:?}"
    );
    assert!(
        notes.iter().all(|n| !n.contains("builder is working")),
        "{notes:?}"
    );
    assert_eq!(
        notes
            .iter()
            .filter(|n| n.contains("builder is needs-you"))
            .count(),
        1,
        "{notes:?}"
    );
    child
        .signal(
            &run,
            json!({"hook_event_name":"PostToolUse","tool_name":"AskUserQuestion"}),
        )
        .await;
    let (rail, digest, _) = readers().await;
    assert_ne!(rail, "needs-you");
    assert_ne!(digest, "needs-you");
}

#[tokio::test]
async fn u8030c_every_wait_kind_survives_every_event_kind() {
    let run = Run::open(1, false).await;
    std::fs::write(run.dir.path().join("per-agent"), "").unwrap();
    let kinds = [
        json!({"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion"}),
        json!({"hook_event_name":"PermissionRequest","tool_name":"Bash"}),
        json!({"hook_event_name":"PermissionRequest","tool_name":"ExitPlanMode"}),
        json!({"hook_event_name":"Elicitation","mcp_server_name":"files","message":"Which?"}),
    ];
    let events = [
        ("PreToolUse", "Read"),
        ("PostToolUse", "Read"),
        ("PostToolUseFailure", "Read"),
        ("SubagentStart", ""),
        ("SubagentStop", ""),
        ("Notification", ""),
        ("PreCompact", ""),
        ("PostCompact", ""),
        ("MessageDisplay", ""),
    ];
    for (n, opening) in kinds.into_iter().enumerate() {
        let peer = peer(&run, &format!("waiter{n}")).await;
        peer.signal(&run, opening.clone()).await;
        assert_eq!(peer.rail_kind(&run).await, "needs-you");
        for (event, tool) in events {
            peer.signal(&run, json!({"hook_event_name":event,"tool_name":tool}))
                .await;
            assert_eq!(
                peer.rail_kind(&run).await,
                "needs-you",
                "{event} after {opening}"
            );
        }
        run.user
            .request(
                "message.send",
                json!({"to":peer.id,"kind":"note","body":"Any news?"}),
            )
            .await
            .unwrap();
        peer.client
            .request("todo.create", json!({"title":"Meanwhile"}))
            .await
            .unwrap();
        assert_eq!(
            peer.rail_kind(&run).await,
            "needs-you",
            "a Message and a Todo after {opening}"
        );
    }
    interrupt_wait::interrupt_rows(&run).await;
    trust_prompt_row(&run, &events).await;
}

async fn trust_prompt_row(run: &Run, events: &[(&str, &str)]) {
    let marker = run.dir.path().join("trust-prompt");
    std::fs::write(&marker, "").unwrap();
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"trusting","cwd":run.dir.path(),"prompt":"Do the one thing."}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    let kind = async || {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id.as_str())
            .unwrap()["status"]["kind"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    until_async(BOUND, "the trust prompt needs-you", async || {
        (kind().await == "needs-you").then_some(())
    })
    .await;
    let signal = async |payload: Value| {
        run.user
            .request(
                "agent.signal",
                json!({"id":id,"attempt":node["attempt"],"payload":payload}),
            )
            .await
            .unwrap();
    };
    for (event, tool) in
        events
            .iter()
            .chain(&[("SessionStart", ""), ("Stop", ""), ("SessionEnd", "")])
    {
        signal(json!({"hook_event_name":event,"tool_name":tool})).await;
        assert_eq!(kind().await, "needs-you", "{event} after the trust prompt");
    }
    run.user
        .request(
            "message.send",
            json!({"to":id,"kind":"note","body":"Any news?"}),
        )
        .await
        .unwrap();
    assert_eq!(
        kind().await,
        "needs-you",
        "a Message after the trust prompt"
    );
}

#[tokio::test]
async fn rq5_the_daemon_shows_the_repl_question() {
    let (run, lead, child) = family().await;
    let readers = async || {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        let status = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == child.id.as_str())
            .unwrap()["status"]
            .clone();
        let digest = lead
            .client
            .request("agent.digest", json!({"id":lead.id}))
            .await
            .unwrap();
        let entry = digest["children"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == "builder")
            .unwrap()["kind"]
            .as_str()
            .unwrap()
            .to_owned();
        (
            status["kind"].as_str().unwrap().to_owned(),
            status["label"].as_str().unwrap().to_owned(),
            entry,
        )
    };
    let hooks = include_str!("../../../agents/tests/fixtures/repl_question/hooks.jsonl");
    let mut open = false;
    let mut answered = false;
    for line in hooks.lines() {
        let payload = serde_json::from_str::<Value>(line).unwrap()["payload"].clone();
        let event = payload["hook_event_name"].as_str().unwrap().to_owned();
        let tool = payload["tool_name"].as_str().unwrap_or("").to_owned();
        if event == "Stop" {
            break;
        }
        child.signal(&run, payload).await;
        if event == "PermissionRequest" && tool == "AskUserQuestion" {
            open = true;
        }
        if event == "PostToolUse" && tool == "AskUserQuestion" {
            open = false;
            answered = true;
        }
        let (kind, label, digest) = readers().await;
        if open {
            assert_eq!(
                (kind.as_str(), label.as_str(), digest.as_str()),
                ("needs-you", "file it as drafted?", "needs-you"),
                "after {event} {tool}"
            );
        } else if answered {
            assert_eq!((kind.as_str(), digest.as_str()), ("working", "working"));
        }
    }
    assert!(answered);
}

#[tokio::test]
async fn tw2_a_digest_after_a_trust_prompt_wake_says_needs_you() {
    let (run, lead, _) = {
        let run = Run::open(1, false).await;
        std::fs::write(run.dir.path().join("per-agent"), "").unwrap();
        let group = run
            .user
            .request(
                "rail.createWorkstream",
                json!({"name":"lead","parent":null}),
            )
            .await
            .unwrap();
        let node = run
            .user
            .request("rail.startDoor", json!({"id":group["id"]}))
            .await
            .unwrap();
        let lead = ready_peer(&run, node).await;
        (run, lead, ())
    };
    std::fs::write(run.dir.path().join("trust-prompt"), "").unwrap();
    let node = lead
        .client
        .request(
            "agent.spawn",
            json!({
                "name":"builder","cwd":run.dir.path(),"role":"job","prompt":"Do the one thing.",
                "order":{"kind":"work","ask":"Do the one thing.","limits":[]},
            }),
        )
        .await
        .unwrap();
    let label = "waiting on a trust prompt for /tmp/extra";
    until_async(BOUND, "the trust prompt needs-you", async || {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == node["id"] && n["status"]["label"] == label)
            .then_some(())
    })
    .await;
    let told = until_async(BOUND, "the Door is told", async || {
        let told: Vec<String> = lead
            .entries()
            .iter()
            .filter_map(|e| e["message"]["content"].as_str().map(str::to_owned))
            .filter(|c| c.contains("builder is"))
            .collect();
        told.iter().any(|c| c.contains("needs-you")).then_some(told)
    })
    .await;
    assert!(
        told.iter()
            .all(|c| !c.contains("builder is working") && !c.contains("builder is starting")),
        "{told:?}"
    );
    assert!(told.iter().any(|c| c.contains(label)), "{told:?}");
    let digest = lead
        .client
        .request("agent.digest", json!({"id":lead.id}))
        .await
        .unwrap();
    let entry = digest["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "builder")
        .unwrap();
    assert_eq!(entry["kind"], "needs-you");
    assert!(
        entry["last"].as_str().unwrap().starts_with(label),
        "{entry}"
    );
}
