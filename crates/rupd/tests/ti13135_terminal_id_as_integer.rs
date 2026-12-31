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

fn params(method: &str, id: Value) -> Value {
    match method {
        "terminal.read" => json!({"id": id, "after": 0}),
        "terminal.search" => json!({"id": id, "pattern": "x"}),
        _ => json!({"id": id}),
    }
}

const METHODS: [&str; 4] = [
    "terminal.screen",
    "terminal.read",
    "terminal.search",
    "terminal.snapshot",
];

#[tokio::test]
async fn ti13135_a_terminal_id_given_as_an_integer_is_the_same_terminal() {
    let (_daemon, user, _dir, _data) = scene().await;
    let opened = user.request("terminal.open", json!({})).await.unwrap();
    let id: u64 = opened["terminal_id"].as_str().unwrap().parse().unwrap();
    for method in METHODS {
        let number = user.request(method, params(method, json!(id))).await;
        let digits = user
            .request(method, params(method, json!(id.to_string())))
            .await;
        assert_eq!(
            number.as_ref().map(|_| ()).map_err(|e| e.to_string()),
            Ok(()),
            "{method}"
        );
        assert!(digits.is_ok(), "{method}: {digits:?}");
        let missing = id + 1000;
        let a = user
            .request(method, params(method, json!(missing)))
            .await
            .unwrap_err();
        let b = user
            .request(method, params(method, json!(missing.to_string())))
            .await
            .unwrap_err();
        assert_eq!(a.to_string(), b.to_string(), "{method}");
        assert!(a.to_string().contains("not found"), "{method}: {a:?}");
    }
}

#[tokio::test]
async fn ti13135_a_terminal_id_that_is_no_number_is_refused() {
    let (_daemon, user, _dir, _data) = scene().await;
    user.request("terminal.open", json!({})).await.unwrap();
    for method in METHODS {
        for bad in [
            json!("abc"),
            json!("-1"),
            json!("5.5"),
            json!(""),
            json!(" 85"),
            json!(1.5),
            json!(true),
            Value::Null,
        ] {
            let err = user
                .request(method, params(method, bad.clone()))
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("invalid params"),
                "{method} {bad}: {err:?}"
            );
        }
    }
}
