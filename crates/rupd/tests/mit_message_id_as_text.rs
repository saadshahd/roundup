use crate::rupd_harness;
use std::path::{Path, PathBuf};

use rpc::Client;
use serde_json::{Value, json};

async fn scene() -> (
    rupd_harness::Rupd,
    Client,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = rupd.with_file_name("rup");
    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
        command
            .current_dir(dir.path())
            .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
            .env("ROUNDUP_RUP_BIN", &rup)
            .env("ROUNDUP_CLAUDE_BIN", &fake)
            .env("ROUNDUP_DATA_DIR", data.path());
    });
    let user = Client::connect(&daemon.socket).await.unwrap();
    (daemon, user, dir, data)
}

async fn message(daemon: &rupd_harness::Rupd, user: &Client) -> u64 {
    let door = user
        .request("rail.createWorkstream", json!({"name": "team"}))
        .await
        .unwrap();
    let sender = Client::connect(&daemon.socket).await.unwrap();
    sender
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": door["id"]}}),
        )
        .await
        .unwrap();
    sender
        .request(
            "message.send",
            json!({"to": "you", "kind": "note", "body": "hi"}),
        )
        .await
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

fn refused() -> Vec<Value> {
    vec![
        json!("abc"),
        json!("-1"),
        json!("5.5"),
        json!(""),
        json!(" 4466"),
        json!(1.5),
        json!(true),
        Value::Null,
    ]
}

#[tokio::test]
async fn mit1_a_message_id_given_as_digits_is_the_same_message() {
    let (daemon, user, _dir, _data) = scene().await;
    let id = message(&daemon, &user).await;
    let number = user
        .request("message.get", json!({"id": id}))
        .await
        .unwrap();
    let digits = user
        .request("message.get", json!({"id": id.to_string()}))
        .await
        .unwrap();
    assert_eq!(number, digits);
}

#[tokio::test]
async fn mit1_a_message_id_that_is_no_number_is_refused() {
    let (daemon, user, _dir, _data) = scene().await;
    message(&daemon, &user).await;
    for bad in refused() {
        let err = user
            .request("message.get", json!({"id": bad}))
            .await
            .unwrap_err();
        let want = format!("invalid params: id must be a number: 4466, not {bad}");
        assert!(err.to_string().contains(&want), "{bad}: {err:?}");
        assert!(!err.to_string().contains("expected u32"), "{bad}: {err:?}");
    }
}
