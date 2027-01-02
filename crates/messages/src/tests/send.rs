use super::*;

#[tokio::test]
async fn b1_send_assigns_sequential_ids_from_is_the_caller_and_touches_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![agent_node("b", Kind::Working)]);

    let first = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    assert_eq!(first["id"], 1);
    assert_eq!(first["from"]["id"], "a");
    assert_eq!(first["to"], "b");
    assert_eq!(first["kind"], "note");
    assert_eq!(first["body"], "hi");
    assert_eq!(first["replyTo"], Value::Null);
    assert_eq!(first["status"], "pending");
    assert_eq!(first["reason"], Value::Null);
    assert!(first["at"].as_i64().unwrap() > 0, "at: {:?}", first["at"]);

    let second = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "question", "body": "ok?"}),
        )
        .await
        .unwrap();
    assert_eq!(second["id"], 2);
    assert_eq!(second["kind"], "question");

    assert_eq!(h.events(), ["message.sent", "message.sent"]);
    assert_eq!(h.touches(1), [(Verb::Wrote, "a".to_owned())]);
}

#[tokio::test]
async fn b1_kind_other_than_note_or_question_is_invalid_params() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "shout", "body": "hi"}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn b1_a_to_that_names_no_actor_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![]);

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "ghost", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn b1_a_to_that_is_a_group_or_the_sender_is_invalid_params() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![node("g", NodeKind::Workstream, false, None)],
    );

    for to in ["g", "a"] {
        let err = h
            .call_as(
                agent("a"),
                "message.send",
                json!({"to": to, "kind": "note", "body": "hi"}),
            )
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            if to == "g" {
                code::CONFLICT
            } else {
                code::INVALID_PARAMS
            },
            "to {to}"
        );
    }
}

#[tokio::test]
async fn b1_a_door_can_receive() {
    let dir = tempfile::tempdir().unwrap();
    let meta = node(
        "m",
        NodeKind::Workstream,
        true,
        Some(Status {
            kind: Kind::Idle,
            label: "status".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        }),
    );
    let h = Harness::new(dir.path(), vec![meta]);

    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "m", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(sent["to"], "m");
}

#[tokio::test]
async fn b1_empty_or_oversized_body_is_invalid_params() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);

    let empty = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": ""}),
        )
        .await
        .unwrap_err();
    let big = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "x".repeat(8193)}),
        )
        .await
        .unwrap_err();

    assert_eq!(
        (empty.code, big.code),
        (code::INVALID_PARAMS, code::INVALID_PARAMS)
    );
}

#[tokio::test]
async fn b1_a_reply_to_that_names_no_message_is_invalid_params() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi", "replyTo": 9}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn b1_reply_to_round_trips_on_a_successful_send() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![agent_node("a", Kind::Idle), agent_node("b", Kind::Idle)],
    );
    let first = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    assert_eq!(first["id"], 1);

    let second = h
        .call_as(
            agent("b"),
            "message.send",
            json!({"to": "a", "kind": "note", "body": "ok", "replyTo": 1}),
        )
        .await
        .unwrap();

    assert_eq!(second["replyTo"], 1);
}

#[tokio::test]
async fn b1_dropped_messages_do_not_count_toward_the_bound_of_32() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Working)]);
    let note = json!({"to": "b", "kind": "note", "body": "hi"});
    for _ in 0..32 {
        let sent = h.call("message.send", note.clone()).await.unwrap();
        h.call("message.drop", json!({"id": sent["id"]}))
            .await
            .unwrap();
    }

    let still_accepted = h.call("message.send", note).await.unwrap();

    assert_eq!(still_accepted["status"], "pending");
}

#[tokio::test]
async fn b8_messages_and_statuses_survive_reopening_and_the_id_sequence_continues() {
    let dir = tempfile::tempdir().unwrap();
    let rail = vec![agent_node("b", Kind::Working)];
    let note = |body: &str| json!({"to": "b", "kind": "note", "body": body});
    {
        let h = Harness::new(dir.path(), rail.clone());
        h.call_as(agent("a"), "message.send", note("still waiting"))
            .await
            .unwrap();
        h.call("message.send", note("taken back")).await.unwrap();
        h.call("message.drop", json!({"id": 2})).await.unwrap();
    }

    let h = Harness::new(dir.path(), rail);
    let pending = h.call("message.get", json!({"id": 1})).await.unwrap();
    assert_eq!(
        (&pending["status"], &pending["reason"]),
        (&json!("pending"), &Value::Null)
    );
    let dropped = h.call("message.get", json!({"id": 2})).await.unwrap();
    assert_eq!(
        (&dropped["status"], &dropped["reason"]),
        (&json!("dropped"), &json!("removed"))
    );

    let next = h.call("message.send", note("again")).await.unwrap();
    assert_eq!(next["id"], 3);
}

#[tokio::test]
async fn b1_a_receiver_that_is_error_is_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Error)]);

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
}

#[tokio::test]
async fn ap2_a_message_to_a_done_agent_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Done)]);

    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(sent["status"], "pending");
}

#[tokio::test]
async fn b1_a_receiver_at_the_bound_of_32_is_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Working)]);
    for n in 0..32 {
        h.call_as(
            agent(&format!("s{n}")),
            "message.send",
            json!({"to": "b", "kind": "note", "body": format!("hi {n}")}),
        )
        .await
        .unwrap();
    }

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(
        err.message,
        "b inbox full: 32 of 32 pending Messages; b must read its inbox first"
    );
}

#[tokio::test]
async fn b1_a_body_of_exactly_8192_bytes_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);

    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "x".repeat(8192)}),
        )
        .await
        .unwrap();

    assert_eq!(sent["status"], "pending");
}

#[tokio::test]
async fn b1_the_bound_of_32_is_per_receiver_not_shared() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![agent_node("b", Kind::Idle), agent_node("c", Kind::Idle)],
    );
    for n in 0..32 {
        h.call_as(
            agent(&format!("s{n}")),
            "message.send",
            json!({"to": "b", "kind": "note", "body": format!("hi {n}")}),
        )
        .await
        .unwrap();
    }

    let to_c = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "c", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(to_c["status"], "pending");
}

#[tokio::test]
async fn b1_a_rejected_call_at_the_bound_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![agent_node("b", Kind::Working)]);
    for n in 0..32 {
        h.call_as(
            agent(&format!("s{n}")),
            "message.send",
            json!({"to": "b", "kind": "note", "body": format!("hi {n}")}),
        )
        .await
        .unwrap();
    }
    h.events();

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(
        h.events(),
        Vec::<String>::new(),
        "the bound check must run before the insert, so a rejected call emits no event"
    );
    let phantom = h.call("message.get", json!({"id": 33})).await.unwrap_err();
    assert_eq!(
        phantom.code,
        code::NOT_FOUND,
        "no row was ever inserted for the rejected call"
    );
}

#[tokio::test]
async fn b1_a_message_to_the_user_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![]);

    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "you", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(sent["to"], "you");
}

#[tokio::test]
async fn b10_a_message_to_the_user_is_delivered_at_once_and_never_fills_their_slots() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![]);

    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "you", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(sent["status"], "delivered");
    assert_eq!(sent["reason"], Value::Null);
    assert_eq!(h.events(), ["message.sent", "message.delivered"]);

    for _ in 0..32 {
        h.call_as(
            agent("a"),
            "message.send",
            json!({"to": "you", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    }
    let still_accepted = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "you", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    assert_eq!(still_accepted["status"], "delivered");
}

#[tokio::test]
async fn b1_a_rejected_call_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);

    let rejected = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "shout", "body": "hi"}),
        )
        .await
        .unwrap_err();
    assert_eq!(rejected.code, code::INVALID_PARAMS);
    assert_eq!(h.events(), Vec::<String>::new());

    let first = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    assert_eq!(first["id"], 1, "the rejected call used no id");
    assert_eq!(
        h.touches(1),
        [(Verb::Wrote, "a".to_owned())],
        "no Touch for the rejected call"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn b1_concurrent_sends_at_the_bound_never_both_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let touches = Arc::new(Touches::in_memory().unwrap());
    let messages = Arc::new(
        Messages::open(
            dir.path(),
            bus.clone(),
            FakeRail::new(vec![agent_node("b", Kind::Working)]),
        )
        .unwrap(),
    );
    let make_ctx = |actor: Actor| Ctx {
        actor,
        bus: bus.clone(),
        touches: Arc::clone(&touches),
    };
    for _ in 0..40 {
        let fresh = storage::fixture().unwrap();
        *messages.inner.store.lock().unwrap() = Store::open(fresh.path()).unwrap();
        for n in 0..31 {
            messages
                .call(
                    &make_ctx(agent(&format!("s{n}"))),
                    "message.send",
                    json!({"to": "b", "kind": "note", "body": format!("hi {n}")}),
                )
                .await
                .unwrap();
        }

        let m1 = Arc::clone(&messages);
        let c1 = make_ctx(agent("x"));
        let m2 = Arc::clone(&messages);
        let c2 = make_ctx(agent("y"));
        let (r1, r2) = tokio::join!(
            tokio::spawn(async move {
                m1.call(
                    &c1,
                    "message.send",
                    json!({"to": "b", "kind": "note", "body": "x"}),
                )
                .await
            }),
            tokio::spawn(async move {
                m2.call(
                    &c2,
                    "message.send",
                    json!({"to": "b", "kind": "note", "body": "y"}),
                )
                .await
            }),
        );
        let successes = [r1.unwrap(), r2.unwrap()]
            .into_iter()
            .filter(Result::is_ok)
            .count();
        assert_eq!(
            successes, 1,
            "exactly one of two sends racing for the last open slot should pass"
        );
    }
}

#[tokio::test]
async fn b1_only_an_agent_or_the_user_is_its_own_receiver() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("a", Kind::Idle)]);
    let to_you = json!({"to": "you", "kind": "note", "body": "hi"});

    let user = h.call("message.send", to_you).await.unwrap_err();
    let agent_self = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "a", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap_err();
    let extension = h
        .call_as(
            ext("a"),
            "message.send",
            json!({"to": "a", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();

    assert_eq!(
        (user.code, agent_self.code),
        (code::INVALID_PARAMS, code::INVALID_PARAMS)
    );
    assert_eq!(extension["status"], "pending");
}

#[tokio::test]
async fn b9724_a_refused_send_still_fails() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), vec![agent_node("b", Kind::Idle)]);
    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": ""}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn b10848_a_missing_replyto_names_the_open_question() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![
            agent_node("c", Kind::Working),
            agent_node("d", Kind::Working),
        ],
    );
    let q = h
        .call_as(
            agent("c"),
            "message.send",
            json!({"to": "d", "kind": "question", "body": "ok?"}),
        )
        .await
        .unwrap();
    let n = q["id"].as_u64().unwrap();

    let err = h
        .call_as(
            agent("d"),
            "message.send",
            json!({"to": "c", "kind": "note", "body": "yes", "replyTo": n + 1}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message
            .starts_with(&format!("replyTo names no Message: {}", n + 1)),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("; your open question from ")
            && err.message.ends_with(&format!(" is {n}")),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn b10848_a_missing_replyto_with_no_open_question_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![
            agent_node("c", Kind::Working),
            agent_node("d", Kind::Working),
        ],
    );

    let err = h
        .call_as(
            agent("d"),
            "message.send",
            json!({"to": "c", "kind": "note", "body": "yes", "replyTo": 9}),
        )
        .await
        .unwrap_err();

    assert_eq!(err.message, "replyTo names no Message: 9");
}

struct NoInbox;

#[async_trait]
impl NoteInbox for NoInbox {
    async fn has_inbox(&self, _: &str) -> bool {
        false
    }

    async fn check(&self, _: &str) -> contracts::agent::Inbox {
        contracts::agent::Inbox::Ok
    }

    async fn write(
        &self,
        _: &str,
        _: &[agents::claude_code::inbox::Entry],
    ) -> Result<(), contracts::agent::Inbox> {
        Ok(())
    }
}

#[tokio::test]
async fn b11558_a_message_to_an_agent_without_a_terminal_waits() {
    use contracts::message::{MessageStatus, Reason};

    let dir = tempfile::tempdir().unwrap();
    let rail = FakeRail::new(vec![
        agent_node("b", Kind::Working),
        agent_node("c", Kind::Working),
    ]);
    let h = Harness::open(dir.path(), rail.clone(), true);
    h.messages.listen();
    let mut completed = h.messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let status = |id: &str, revision: &str, kind: Kind| {
        h.bus.emit(
            Actor::daemon(),
            EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
                end: None,
                ended: false,
                id: id.into(),
                attempt: contracts::agent::Ordinal::parse("1").unwrap(),
                status_revision: contracts::agent::Ordinal::parse(revision).unwrap(),
                status: Status {
                    kind,
                    label: "test".into(),
                    since: 0,
                    finished: "0".into(),
                    waiting: None,
                },
            })),
        );
    };
    let settled = || {
        let mut completed = h.messages.inner.completed.subscribe();
        async move {
            tokio::time::timeout(std::time::Duration::from_secs(30), async {
                while completed.recv().await.unwrap() != "on_status" {}
            })
            .await
            .expect("status reconciliation completed");
        }
    };
    let send = |to: &str, body: &str| {
        h.call_as(
            agent("a"),
            "message.send",
            json!({"to": to, "kind": "note", "body": body}),
        )
    };

    let typed_dir = tempfile::tempdir().unwrap();
    let typed = Messages::open(
        typed_dir.path(),
        Bus::new(),
        FakeRail::new(vec![agent_node("b", Kind::Working)]),
    )
    .unwrap();
    typed.set_inbox(Arc::new(NoInbox));
    let waiting = typed
        .call(
            &h.ctx(agent("a")),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap();
    assert_eq!(waiting["status"], "pending");

    let first = send("b", "one").await.unwrap();
    let second = send("b", "two").await.unwrap();
    let dropped = send("c", "three").await.unwrap();
    for sent in [&first, &second, &dropped] {
        assert_eq!(sent["status"], "pending");
    }
    assert_eq!(h.inbox.written(), Vec::<u32>::new());

    *rail.0.lock().unwrap() = vec![
        edit(at(agent_node("b", Kind::Idle), "1", "2"), |door| {
            door.terminal_id = Some("terminal-b".into());
        }),
        agent_node("c", Kind::Working),
    ];
    let waiting = settled();
    status("b", "2", Kind::Idle);
    waiting.await;
    assert_eq!(
        h.inbox.typed(),
        [
            ("b".to_owned(), "one".to_owned()),
            ("b".to_owned(), "two".to_owned())
        ]
    );
    for sent in [&first, &second] {
        let read = h
            .call_as(agent("b"), "message.get", json!({"id": sent["id"]}))
            .await
            .unwrap();
        assert_eq!(read["status"], "delivered");
    }

    rail.0.lock().unwrap().retain(|n| n.id != "c");
    h.bus.emit(Actor::daemon(), EventData::RailChanged);
    let waiting = settled();
    status("c", "2", Kind::Done);
    waiting.await;
    let gone = h
        .messages
        .thread("c")
        .unwrap()
        .into_iter()
        .map(|m| (m.status, m.reason))
        .collect::<Vec<_>>();
    assert_eq!(gone, [(MessageStatus::Dropped, Some(Reason::ReceiverGone))]);
    assert_eq!(h.inbox.written().len(), 2);
}

fn stopped_node(id: &str, resumable: bool, kind: Kind) -> RailNode {
    edit(at(agent_node(id, kind), "1", "1"), |door| {
        door.terminal_id = None;
        door.can_resume = resumable;
        door.status.as_mut().unwrap().label = contracts::agent::STOPPED_LABEL.into();
    })
}

fn without_inbox(dir: &std::path::Path, nodes: Vec<RailNode>) -> Messages {
    let messages = Messages::open(dir, Bus::new(), FakeRail::new(nodes)).unwrap();
    messages.set_inbox(Arc::new(NoInbox));
    messages
}

async fn send_to(messages: &Messages, to: &str) -> Result<Value, RpcError> {
    let ctx = Ctx {
        actor: agent("a"),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let params = json!({"to": to, "kind": "note", "body": "nine fixes"});
    messages.call(&ctx, "message.send", params).await
}

#[tokio::test]
async fn b13608_a_message_to_a_stopped_resumable_agent_waits() {
    let dir = tempfile::tempdir().unwrap();
    let messages = without_inbox(dir.path(), vec![stopped_node("b", true, Kind::Idle)]);
    let sent = send_to(&messages, "b").await.unwrap();
    assert_eq!(sent["status"], "pending");
    assert_eq!(sent["waiting"], crate::failure::RECEIVER_STOPPED);

    let dir = tempfile::tempdir().unwrap();
    let rail = FakeRail::new(vec![stopped_node("b", true, Kind::Idle)]);
    let h = Harness::open(dir.path(), rail.clone(), true);
    h.messages.listen();
    let mut completed = h.messages.inner.completed.subscribe();
    while completed.recv().await.unwrap() != "initial" {}
    let sent = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "b", "kind": "note", "body": "nine fixes"}),
        )
        .await
        .unwrap();
    assert_eq!(sent["status"], "pending");
    assert_eq!(h.inbox.typed(), Vec::<(String, String)>::new());

    *rail.0.lock().unwrap() = vec![edit(at(agent_node("b", Kind::Idle), "1", "2"), |door| {
        door.terminal_id = Some("terminal-b".into());
    })];
    let mut completed = h.messages.inner.completed.subscribe();
    h.bus.emit(
        Actor::daemon(),
        EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
            end: None,
            ended: false,
            id: "b".into(),
            attempt: contracts::agent::Ordinal::parse("1").unwrap(),
            status_revision: contracts::agent::Ordinal::parse("2").unwrap(),
            status: Status {
                kind: Kind::Idle,
                label: "test".into(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
        })),
    );
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        while completed.recv().await.unwrap() != "on_status" {}
    })
    .await
    .expect("status reconciliation completed");
    assert_eq!(h.inbox.typed(), [("b".to_owned(), "nine fixes".to_owned())]);
}

#[tokio::test]
async fn b13608_a_message_to_an_agent_that_cannot_resume_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut unlabelled = stopped_node("d", true, Kind::Done);
    unlabelled
        .door_mut()
        .unwrap()
        .status
        .as_mut()
        .unwrap()
        .label = "finished".into();
    let messages = without_inbox(
        dir.path(),
        vec![stopped_node("c", false, Kind::Idle), unlabelled],
    );
    for to in ["c", "d"] {
        let err = send_to(&messages, to).await.unwrap_err();
        assert_eq!(
            err.message,
            format!("{to} cannot receive a Message: no Terminal is attached")
        );
        assert!(messages.thread(to).unwrap().is_empty());
    }
}
