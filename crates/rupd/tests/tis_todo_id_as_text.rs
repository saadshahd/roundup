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

fn bodies(id: Value) -> Vec<(&'static str, Value)> {
    vec![
        ("todo.assign", json!({"id": id, "owner": null})),
        ("todo.update", json!({"id": id, "title": "renamed"})),
        ("todo.move", json!({"id": id, "home": null})),
        ("todo.reorder", json!({"id": id, "before": null})),
        ("todo.ask", json!({"id": id, "text": "which?"})),
        ("todo.answer", json!({"id": id, "text": "this"})),
        ("todo.comment", json!({"id": id, "body": "note"})),
    ]
}

#[tokio::test]
async fn tis3_every_todo_method_with_an_id_takes_digits() {
    let (_daemon, user, _dir, _data) = scene().await;
    for (method, _) in bodies(json!(0)) {
        let id = todo(&user).await;
        let number = bodies(json!(id))
            .into_iter()
            .find(|(m, _)| *m == method)
            .unwrap()
            .1;
        let digits = bodies(json!(id.to_string()))
            .into_iter()
            .find(|(m, _)| *m == method)
            .unwrap()
            .1;
        let by_number = user
            .request(method, number)
            .await
            .map_err(|e| e.to_string());
        let by_digits = user
            .request(method, digits)
            .await
            .map_err(|e| e.to_string());
        if let Err(e) = &by_digits {
            assert!(!e.contains("invalid params"), "{method}: {e}");
        }
        assert_eq!(by_number.is_ok(), by_digits.is_ok(), "{method}");

        let before = user.request("todo.get", json!({"id": id})).await.unwrap();
        for bad in refused() {
            let body = bodies(bad.clone())
                .into_iter()
                .find(|(m, _)| *m == method)
                .unwrap()
                .1;
            let err = user.request(method, body).await.unwrap_err();
            let want = format!("invalid params: id must be a number: 529, not {bad}");
            assert!(err.to_string().contains(&want), "{method} {bad}: {err:?}");
        }
        let after = user.request("todo.get", json!({"id": id})).await.unwrap();
        assert_eq!(before, after, "{method}");
    }
}
