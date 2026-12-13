#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
use std::sync::Arc;
use std::time::Duration;

use contracts::EventData;
use rpc::{Client, RpcError};
use serde_json::{Value, json};
use tokio::net::UnixListener;
use tokio::sync::Barrier;

const ROUNDS: usize = 12;

async fn together(
    socket: &std::path::Path,
    delete_first: bool,
    delete: (&'static str, Value),
    other: (&'static str, Value),
) -> (Result<Value, RpcError>, Result<Value, RpcError>) {
    let barrier = Arc::new(Barrier::new(2));
    let send = |call: (&'static str, Value), pause: bool| {
        let barrier = barrier.clone();
        let socket = socket.to_owned();
        tokio::spawn(async move {
            let client = Client::connect(&socket).await.unwrap();
            barrier.wait().await;
            if pause {
                tokio::task::yield_now().await;
            }
            client.request(call.0, call.1).await
        })
    };
    let deleting = send(delete, !delete_first);
    let writing = send(other, delete_first);
    (deleting.await.unwrap(), writing.await.unwrap())
}

async fn one_case(method: &'static str) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    let user = Client::connect(&socket).await.unwrap();
    let mut events = Client::connect(&socket).await.unwrap();
    events.request("events.subscribe", ()).await.unwrap();
    let ws = user
        .request("rail.createWorkstream", json!({"name": "w"}))
        .await
        .unwrap()["id"]
        .clone();

    for round in 0..ROUNDS {
        let name = format!("pad{round}");
        user.request("pad.create", json!({"name": name, "text": "first\n"}))
            .await
            .unwrap();
        let mut delete_params = json!({"name": name, "operation": format!("del{round}")});
        let other = match method {
            "pad.append" => ("pad.append", json!({"name": name, "text": "appended\n"})),
            "pad.move" => ("pad.move", json!({"name": name, "home": ws})),
            _ => {
                let gone = user
                    .request(
                        "pad.delete",
                        json!({"name": name, "operation": format!("first{round}")}),
                    )
                    .await
                    .unwrap();
                user.request(
                    "pad.restore",
                    json!({"project": gone["project"], "operation": format!("first{round}")}),
                )
                .await
                .unwrap();
                let read = user
                    .request("pad.read", json!({"name": name}))
                    .await
                    .unwrap();
                (
                    "pad.redoDelete",
                    json!({"project": gone["project"], "restoredOperation": format!("first{round}"),
                        "operation": format!("redo{round}"), "expectedIncarnation": read["incarnation"],
                        "expectedRevision": read["revision"], "expectedHome": read["home"]}),
                )
            }
        };
        delete_params["operation"] = json!(format!("del{round}"));
        while tokio::time::timeout(Duration::from_millis(20), events.next_event())
            .await
            .is_ok()
        {}

        let (deleted, written) = together(
            &socket,
            round % 2 == 0,
            ("pad.delete", delete_params),
            other,
        )
        .await;

        let mut seen: Vec<&str> = Vec::new();
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(100), events.next_event()).await
        {
            match event.data {
                EventData::PadChanged(p) if p.name == name => seen.push("changed"),
                _ => {}
            }
        }
        let read = user.request("pad.read", json!({"name": name})).await;
        let listed = user.request("pad.list", Value::Null).await.unwrap();
        let listed = listed
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["name"] == name);
        let gone = matches!(&read, Err(e) if e.code == rpc::code::NOT_FOUND);
        assert_eq!(
            listed, !gone,
            "{method} round {round}: Pad file and listing disagree"
        );
        let removals = usize::from(deleted.is_ok())
            + usize::from(method == "pad.redoDelete" && written.is_ok());
        assert_eq!(
            gone,
            removals > 0,
            "{method} round {round}: gone={gone} deleted={deleted:?} other={written:?}"
        );
        let changed = seen.len();
        assert_eq!(
            changed,
            removals + usize::from(method != "pad.redoDelete" && written.is_ok()),
            "{method} round {round}: {seen:?}"
        );
        if method == "pad.append" {
            if let (Ok(deleted), Ok(_)) = (&deleted, &written) {
                assert!(
                    deleted["pad"]["text"]
                        .as_str()
                        .unwrap()
                        .contains("appended"),
                    "{method} round {round}: the delete answered before an append that succeeded"
                );
            }
            if !gone {
                assert!(read.unwrap()["text"].as_str().unwrap().contains("appended"));
            }
        }
        if method != "pad.redoDelete" && written.is_err() {
            assert!(
                gone,
                "{method} round {round}: the write failed on a Pad that exists"
            );
        }
    }
    server.abort();
}

macro_rules! cases {
    ($($case:ident: $method:literal),* $(,)?) => {
        mod hm9403a_a_delete_and_an_append_leave_one_consistent_pad {
            $(
                #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
                async fn $case() {
                    super::one_case($method).await;
                }
            )*
        }
    };
}

cases! {
    pad_append: "pad.append",
    pad_move: "pad.move",
    pad_redo_delete: "pad.redoDelete",
}
