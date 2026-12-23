#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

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

async fn todo(user: &Client) -> u64 {
    user.request("todo.create", json!({"title": "t"}))
        .await
        .unwrap()["id"]
        .as_u64()
        .unwrap()
}

const METHODS: [&str; 4] = ["todo.complete", "todo.get", "todo.reopen", "todo.comments"];

#[tokio::test]
async fn tis1_a_todo_id_given_as_digits_is_the_same_todo() {
    let (_daemon, user, _dir, _data) = scene().await;
    let id = todo(&user).await;
    for method in METHODS {
        let number = user.request(method, json!({"id": id})).await.unwrap();
        let digits = user
            .request(method, json!({"id": id.to_string()}))
            .await
            .unwrap();
        if method == "todo.complete" || method == "todo.reopen" {
            assert_eq!(number["id"], digits["id"], "{method}");
        } else {
            assert_eq!(number, digits, "{method}");
        }
    }
}

fn refused() -> Vec<Value> {
    vec![
        json!("abc"),
        json!("-1"),
        json!("5.5"),
        json!(""),
        json!(" 529"),
        json!(1.5),
        json!(true),
        Value::Null,
    ]
}

#[tokio::test]
async fn tis1_a_todo_id_that_is_no_number_is_refused() {
    let (_daemon, user, _dir, _data) = scene().await;
    let id = todo(&user).await;
    for method in METHODS {
        for bad in refused() {
            let err = user.request(method, json!({"id": bad})).await.unwrap_err();
            assert!(
                err.to_string().contains("invalid params"),
                "{method} {bad}: {err:?}"
            );
        }
    }
    assert!(
        !user.request("todo.get", json!({"id": id})).await.unwrap()["done"]
            .as_bool()
            .unwrap()
    );
}

#[tokio::test]
async fn tis2_a_refused_todo_id_names_its_field_and_fix() {
    let (_daemon, user, _dir, _data) = scene().await;
    for bad in refused() {
        let err = user
            .request("todo.complete", json!({"id": bad}))
            .await
            .unwrap_err();
        let want = format!("invalid params: id must be a number: 529, not {bad}");
        assert!(err.to_string().contains(&want), "{bad}: {err:?}");
    }
}
