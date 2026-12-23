#![allow(clippy::disallowed_methods)]
use super::guest::cut_signal;
use super::*;
use crate::auto_tests::call as owner_call;
use crate::tests::daemon_in;
use contracts::event::{Event, EventData};

const NODE: &str = "nodekey:alex-laptop";

struct Room {
    daemon: Daemon,
    _dir: tempfile::TempDir,
    shared: String,
    other: String,
}

async fn room() -> Room {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon_in(dir.path());
    let shared = owner_call(&daemon, "rail.createWorkstream", json!({"name":"Shared"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = owner_call(&daemon, "rail.createWorkstream", json!({"name":"Other"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    daemon.admit_guest(&shared, "alex", NODE);
    Room {
        daemon,
        _dir: dir,
        shared,
        other,
    }
}

impl Room {
    fn guest(&self) -> (Conn, mpsc::UnboundedReceiver<Frame>) {
        let (events, rx) = mpsc::unbounded_channel();
        let mut conn = Conn {
            actor: Actor::user(),
            attested: false,
            settings_granted: false,
            guest: None,
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        self.daemon
            .bind_guest(
                &mut conn,
                &self.shared,
                "Alex",
                NODE,
                Some("alex-agent".into()),
            )
            .unwrap();
        (conn, rx)
    }

    async fn as_guest(
        &self,
        conn: &mut Conn,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        let reply = self.daemon.guest_answer(conn, method, params).await?;
        match reply {
            rpc::Reply::Value(value) => Ok(value),
            _ => panic!("a stream reply"),
        }
    }

    async fn pad_in(&self, name: &str, home: &str) {
        owner_call(&self.daemon, "pad.create", json!({"name":name,"text":"v1"})).await;
        owner_call(&self.daemon, "pad.move", json!({"name":name,"home":home})).await;
    }

    async fn todo_in(&self, title: &str, home: &str) -> u64 {
        let todo = owner_call(&self.daemon, "todo.create", json!({"title":title})).await;
        let id = todo["id"].as_u64().unwrap();
        owner_call(&self.daemon, "todo.move", json!({"id":id,"home":home})).await;
        id
    }
}

fn code_of(result: Result<Value, RpcError>) -> i64 {
    result.unwrap_err().code
}

#[tokio::test]
async fn sh14_a_method_off_the_table_is_refused() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    for method in [
        "agent.spawn",
        "terminal.write",
        "fs.read",
        "git.status",
        "share.accept",
        "share.deny",
        "share.remove",
        "share.revoke",
        "share.knocks",
        "rail.tree",
    ] {
        let got = room.as_guest(&mut guest, method, json!({})).await;
        assert_eq!(code_of(got), code::METHOD_NOT_FOUND, "{method}");
    }
    room.pad_in("notes", &room.shared).await;
    let read = room
        .as_guest(&mut guest, "pad.read", json!({"name":"notes"}))
        .await
        .unwrap();
    assert_eq!(read["text"], "v1");
}

#[tokio::test]
async fn sh14_the_owner_keeps_every_policy_method() {
    let room = room().await;
    let (events, _rx) = mpsc::unbounded_channel();
    let mut owner = Conn {
        actor: Actor::user(),
        attested: false,
        settings_granted: false,
        guest: None,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    room.pad_in("notes", &room.other).await;
    let read = room
        .daemon
        .route(&mut owner, "pad.read", json!({"name":"notes"}))
        .await
        .unwrap();
    assert_eq!(read["home"], room.other);
    let all = room
        .daemon
        .route(&mut owner, "todo.list", Value::Null)
        .await
        .unwrap();
    assert!(all.is_array());
    assert!(
        room.daemon
            .route(&mut owner, "agent.nope", json!({}))
            .await
            .is_err_and(|err| err.code == code::METHOD_NOT_FOUND)
    );
}

#[tokio::test]
async fn sh15_a_removed_guest_is_refused_at_the_next_call() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    room.pad_in("notes", &room.shared).await;
    let cut = cut_signal(&guest).unwrap();
    room.as_guest(&mut guest, "pad.read", json!({"name":"notes"}))
        .await
        .unwrap();
    room.daemon.remove_guest(&room.shared, "alex");
    let refused = room
        .as_guest(&mut guest, "pad.read", json!({"name":"notes"}))
        .await;
    assert_eq!(code_of(refused), code::FORBIDDEN);
    tokio::time::timeout(std::time::Duration::from_secs(1), cut.notified())
        .await
        .expect("the refused call cuts the connection");
    let (events, _rx) = mpsc::unbounded_channel();
    let mut again = Conn {
        actor: Actor::user(),
        attested: false,
        settings_granted: false,
        guest: None,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    assert!(
        room.daemon
            .bind_guest(&mut again, &room.shared, "alex", NODE, None)
            .is_err()
    );
    assert!(again.guest.is_none());
}

#[tokio::test]
async fn sh16_a_pad_of_another_home_is_refused() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    room.pad_in("mine", &room.shared).await;
    room.pad_in("theirs", &room.other).await;
    let todo_mine = room.todo_in("mine", &room.shared).await;
    let todo_theirs = room.todo_in("theirs", &room.other).await;
    for (method, params) in [
        ("pad.read", json!({"name":"theirs"})),
        (
            "pad.write",
            json!({"name":"theirs","text":"x","expectedRevision":1}),
        ),
        ("todo.get", json!({"id":todo_theirs})),
        (
            "todo.update",
            json!({"id":todo_theirs,"title":"x","expectedRevision":1}),
        ),
    ] {
        let got = room.as_guest(&mut guest, method, params).await;
        assert_eq!(code_of(got), code::NOT_FOUND, "{method}");
    }
    let theirs = owner_call(&room.daemon, "pad.read", json!({"name":"theirs"})).await;
    assert_eq!(theirs["text"], "v1");
    let pads = room
        .as_guest(&mut guest, "pad.list", Value::Null)
        .await
        .unwrap();
    let names: Vec<_> = pads
        .as_array()
        .unwrap()
        .iter()
        .map(|pad| pad["name"].clone())
        .collect();
    assert_eq!(names, [json!("mine")]);
    let todos = room
        .as_guest(&mut guest, "todo.list", Value::Null)
        .await
        .unwrap();
    let ids: Vec<_> = todos
        .as_array()
        .unwrap()
        .iter()
        .map(|todo| todo["id"].clone())
        .collect();
    assert_eq!(ids, [json!(todo_mine)]);
    let created = room
        .as_guest(
            &mut guest,
            "todo.create",
            json!({"title":"new","home":room.other,"owner":Actor::user()}),
        )
        .await
        .unwrap();
    assert_eq!(created["home"], room.shared);
    assert_eq!(created["owner"], Value::Null);
}

#[tokio::test]
async fn sh16_guest_writes_need_expected_revision() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    room.pad_in("notes", &room.shared).await;
    let todo = room.todo_in("t", &room.shared).await;
    for (method, params) in [
        ("pad.write", json!({"name":"notes","text":"x"})),
        ("pad.append", json!({"name":"notes","text":"x"})),
        (
            "pad.appendSection",
            json!({"name":"notes","heading":"h","text":"x"}),
        ),
        ("todo.update", json!({"id":todo,"title":"x"})),
        ("todo.complete", json!({"id":todo})),
    ] {
        let got = room.as_guest(&mut guest, method, params).await;
        assert_eq!(code_of(got), code::INVALID_PARAMS, "{method}");
    }
    let stale = room
        .as_guest(
            &mut guest,
            "pad.write",
            json!({"name":"notes","text":"x","expectedRevision":9}),
        )
        .await;
    assert_eq!(code_of(stale), code::CONFLICT);
    let stale_append = room
        .as_guest(
            &mut guest,
            "pad.append",
            json!({"name":"notes","text":"x","expectedRevision":9}),
        )
        .await;
    assert_eq!(code_of(stale_append), code::CONFLICT);
    let stale_todo = room
        .as_guest(
            &mut guest,
            "todo.update",
            json!({"id":todo,"title":"x","expectedRevision":9}),
        )
        .await;
    assert_eq!(code_of(stale_todo), code::CONFLICT);
    let notes = owner_call(&room.daemon, "pad.read", json!({"name":"notes"})).await;
    assert_eq!(notes["text"], "v1");
}

#[tokio::test]
async fn sh16_guest_events_are_that_home_only() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    room.pad_in("mine", &room.shared).await;
    room.pad_in("theirs", &room.other).await;
    let sees = room.daemon.guest_sees(&room.shared);
    let changed = |name: &str| Event {
        seq: None,
        actor: Actor::user(),
        data: EventData::PadChanged(contracts::pad::PadName { name: name.into() }),
    };
    assert!(sees(&changed("mine")));
    assert!(!sees(&changed("theirs")));
    let terminal = Event {
        seq: None,
        actor: Actor::user(),
        data: EventData::RailChanged,
    };
    assert!(sees(&terminal));
    room.as_guest(&mut guest, "events.subscribe", json!({}))
        .await
        .unwrap();
}

#[tokio::test]
async fn sh17_a_guest_note_lands_as_a_message_from_alex() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    let sent = room
        .as_guest(
            &mut guest,
            "message.send",
            json!({"to":room.shared,"kind":"note","body":"hi","replyTo":1}),
        )
        .await
        .unwrap();
    assert_eq!(sent["from"]["kind"], "guest");
    assert_eq!(sent["from"]["id"], "alex");
    assert_eq!(sent["to"], room.shared);
    let elsewhere = room
        .as_guest(
            &mut guest,
            "message.send",
            json!({"to":room.other,"kind":"note","body":"hi"}),
        )
        .await;
    assert_eq!(code_of(elsewhere), code::FORBIDDEN);
    let agent = room
        .as_guest(
            &mut guest,
            "message.send",
            json!({"to":"alex-agent","kind":"note","body":"hi"}),
        )
        .await;
    assert_eq!(code_of(agent), code::FORBIDDEN);
}

#[tokio::test]
async fn bd3_a_guest_reads_and_edits_only_the_shared_boards() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    let shared = room
        .as_guest(
            &mut guest,
            "board.edit",
            json!({"home": room.shared, "expectedRevision": 1, "ops": [
                {"op": "add", "item": {"id": "s1", "element": {"type": "ellipse", "x": 1.0, "y": 2.0, "width": 6.0, "height": 6.0}}}
            ]}),
        )
        .await
        .unwrap();
    assert_eq!(shared["revision"], 2);
    let board = room
        .as_guest(&mut guest, "board.read", json!({"home": room.shared}))
        .await
        .unwrap();
    let shape = &board["items"].as_array().unwrap()[0];
    assert_eq!(shape["id"], json!("s1"));
    assert_eq!(
        shape["owner"]["kind"],
        json!("guest"),
        "the Daemon stamps the Guest"
    );
    assert_eq!(shape["owner"]["id"], json!("alex"));

    for (method, params) in [
        ("board.read", json!({"home": room.other})),
        (
            "board.edit",
            json!({"home": room.other, "expectedRevision": 1, "ops": []}),
        ),
    ] {
        let got = room.as_guest(&mut guest, method, params).await;
        assert_eq!(code_of(got), code::NOT_FOUND, "{method}");
    }
    let presence = room
        .as_guest(
            &mut guest,
            "board.presence",
            json!({"home": room.shared, "holding": [], "acting": null}),
        )
        .await;
    assert_eq!(code_of(presence), code::METHOD_NOT_FOUND);
}

#[tokio::test]
async fn bd3_a_guest_write_carries_expected_revision() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    let missing = room
        .as_guest(
            &mut guest,
            "board.edit",
            json!({"home": room.shared, "ops": []}),
        )
        .await;
    assert_eq!(code_of(missing), code::INVALID_PARAMS);
    let stale = room
        .as_guest(
            &mut guest,
            "board.edit",
            json!({"home": room.shared, "expectedRevision": 9, "ops": []}),
        )
        .await;
    assert_eq!(code_of(stale), code::CONFLICT);
}

#[tokio::test]
async fn bd3_a_guest_hears_only_its_boards_changes() {
    let room = room().await;
    let (_guest, _rx) = room.guest();
    let sees = room.daemon.guest_sees(&room.shared);
    let changed = |home: &str| Event {
        seq: None,
        actor: Actor::user(),
        data: EventData::BoardChanged { home: home.into() },
    };
    assert!(sees(&changed(&room.shared)));
    assert!(!sees(&changed(&room.other)));
}

#[tokio::test]
async fn sh17_the_actor_comes_from_the_connection() {
    let room = room().await;
    let (mut guest, _rx) = room.guest();
    room.pad_in("notes", &room.shared).await;
    let forged = json!({"kind":"user","id":"user","parent":null});
    let created = room
        .as_guest(
            &mut guest,
            "todo.create",
            json!({"title":"t","actor":forged,"creator":forged}),
        )
        .await
        .unwrap();
    let want = json!({"kind":"guest","id":"alex","parent":"alex-agent"});
    assert_eq!(created["creator"], want);
    room.as_guest(
        &mut guest,
        "pad.write",
        json!({"name":"notes","text":"v2","expectedRevision":1,"actor":forged}),
    )
    .await
    .unwrap();
    let written = owner_call(
        &room.daemon,
        "pad.read",
        json!({"name":"notes","revision":2}),
    )
    .await;
    assert_eq!(written["writtenBy"], want);
}

#[tokio::test]
async fn sh45_a_joined_guest_edits_over_the_same_connection() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    let room = room().await;
    let (client, server) = UnixStream::pair().unwrap();
    let handler = tokio::spawn(crate::connection::handle(server, Arc::new(room.daemon)));
    let (read, mut write) = client.into_split();
    let mut lines = BufReader::new(read).lines();
    let greeting = json!({"peer": NODE});
    let calls = [
        json!({"id":1,"method":"share.join","params":{"workstream":room.shared,"login":"alex"}}),
        json!({"id":2,"method":"todo.create","params":{"title":"from alex"}}),
        json!({"id":3,"method":"todo.list","params":{}}),
    ];
    let mut wire = format!("{greeting}\n");
    for call in &calls {
        wire.push_str(&format!("{call}\n"));
    }
    write.write_all(wire.as_bytes()).await.unwrap();
    let mut replies = std::collections::HashMap::new();
    while replies.len() < calls.len() {
        let frame: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        if let Some(id) = frame["id"].as_u64() {
            replies.insert(id, frame);
        }
    }
    for id in 1..=3 {
        assert!(
            replies[&id].get("error").is_none(),
            "call {id}: {}",
            replies[&id]
        );
    }
    assert_eq!(replies[&2]["result"]["creator"]["id"], "alex");
    drop(write);
    drop(lines);
    handler.await.unwrap().unwrap();
}

#[tokio::test]
async fn sh47_a_call_past_its_deadline_is_never_run() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    let room = room().await;
    let (client, server) = UnixStream::pair().unwrap();
    let handler = tokio::spawn(crate::connection::handle(server, Arc::new(room.daemon)));
    let (read, mut write) = client.into_split();
    let mut lines = BufReader::new(read).lines();
    let now = provenance::now_ms();
    let calls = [
        json!({"peer": NODE}),
        json!({"id":1,"method":"share.join","params":{"workstream":room.shared,"login":"alex"}}),
        json!({"id":2,"method":"todo.create","params":{"title":"late"},"deadline":now - 1}),
        json!({"id":3,"method":"todo.create","params":{"title":"on time"},"deadline":now + 60_000}),
        json!({"id":4,"method":"todo.list","params":{}}),
    ];
    let wire: String = calls.iter().map(|call| format!("{call}\n")).collect();
    write.write_all(wire.as_bytes()).await.unwrap();
    let mut replies = std::collections::HashMap::new();
    while replies.len() < 4 {
        let frame: Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        if let Some(id) = frame["id"].as_u64() {
            replies.insert(id, frame);
        }
    }
    assert!(
        replies[&2]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("deadline")
    );
    let titles: Vec<&str> = replies[&4]["result"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|todo| todo["title"].as_str())
        .collect();
    assert_eq!(titles, ["on time"]);
    drop(write);
    drop(lines);
    handler.await.unwrap().unwrap();
}

#[tokio::test]
async fn sh48_every_answer_carries_the_owners_clock() {
    let room = room().await;
    let (mut conn, _rx) = room.guest();
    conn.peer_key = Some(NODE.into());
    let before = provenance::now_ms();
    let ok = room
        .daemon
        .dispatch(
            &mut conn,
            &json!({"id":1,"method":"todo.list","params":{}}).to_string(),
            None,
        )
        .await
        .unwrap()
        .into_value()
        .unwrap();
    let refused = room
        .daemon
        .dispatch(
            &mut conn,
            &json!({"id":2,"method":"agent.spawn","params":{}}).to_string(),
            None,
        )
        .await
        .unwrap()
        .into_value()
        .unwrap();
    for answer in [&ok, &refused] {
        assert!(answer["at"].as_i64().unwrap() >= before, "{answer}");
    }
    assert!(ok.get("result").is_some() && ok["result"].get("at").is_none());
    assert!(refused["error"].get("at").is_none());
}
