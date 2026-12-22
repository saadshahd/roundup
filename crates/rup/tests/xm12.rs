#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use rupd::test_support::request_of;
use serde_json::{Value, json};

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;
#[path = "common/output.rs"]
mod output;
#[path = "common/stand_in.rs"]
mod stand_in;
use output::{code, err, out};
use stand_in::{on, stand_in};

#[tokio::test]
async fn xm12_rup_ext_commands_are_in_help_and_exit_codes_hold() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ext.sock");
    let staged = json!({"id":"s1","name":"fresh","source":"./x","version":"0.1.0","uses":["decide"],"added":[]});
    let mut seen = stand_in(
        &socket,
        vec![
            ("extension.stage", staged),
            ("extension.install", json!({"dir":"fresh"})),
            ("extension.remove", Value::Null),
            ("extension.list", json!([])),
        ],
    );
    let run = on(&socket);
    let help = out(&run.rup(&["help"]).await);
    assert!(help.contains("rup ext list | add"), "{help}");
    let help = run.rup(&["help", "ext"]).await;
    assert_eq!(code(&help), 0);
    assert!(out(&help).contains("rup ext key <extension> <setting>"));
    let added = run.rup(&["ext", "add", "./x", "--yes"]).await;
    assert_eq!(code(&added), 0, "{}", err(&added));
    assert_eq!(
        request_of(&mut seen, "extension.stage").await,
        json!({"source":"./x"})
    );
    assert_eq!(
        request_of(&mut seen, "extension.install").await,
        json!({"id":"s1"})
    );
    assert_eq!(code(&run.rup(&["ext", "remove", "fresh"]).await), 0);
    assert_eq!(code(&run.rup(&["ext", "list"]).await), 0);
    assert_eq!(code(&run.rup(&["ext", "bogus"]).await), 2);
    let gone = on(&dir.path().join("none.sock"))
        .rup(&["ext", "list"])
        .await;
    assert_eq!(code(&gone), 1);
}
