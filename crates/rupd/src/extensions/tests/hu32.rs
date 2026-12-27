use std::collections::BTreeSet;

use contracts::Kind;
use contracts::extension::SetSettingParams;
use serde_json::{Value, json};

use super::hu14::{Run, started};
use crate::ci_notes;

const NOTE: &str = "use the second fixture instead";

async fn running() -> (Run, Value) {
    let mut run = started().await;
    run.apply(&run.status(1, Kind::Working, "building")).await;
    let (nodes, _) = run.ci_nodes().await;
    let id = nodes[0]["id"].clone();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    (run, id)
}

fn switch(run: &Run, on: bool) {
    let daemon = &run.fx.daemon;
    daemon
        .extensions
        .set_setting(
            daemon,
            SetSettingParams {
                dir: "hum".into(),
                name: "noteToCiAgent".into(),
                value: json!(on),
            },
        )
        .unwrap();
}

fn notes_on_origin(run: &Run) -> String {
    let done = std::process::Command::new("git")
        .args(["ls-remote", "origin", "refs/roundup/notes/k1/*"])
        .current_dir(&run.fx.daemon.project)
        .output()
        .unwrap();
    String::from_utf8_lossy(&done.stdout).into_owned()
}

#[tokio::test]
async fn hu32_a_note_reaches_the_agent_when_its_turn_ends() {
    let (mut run, id) = running().await;
    switch(&run, true);
    let sent = run
        .user
        .call(
            "message.send",
            json!({"to": id, "kind": "note", "body": NOTE, "replyTo": null}),
        )
        .await;
    assert!(sent["error"].is_null(), "{sent}");
    assert_eq!(notes_on_origin(&run).lines().count(), 1);

    let mut delivered = BTreeSet::new();
    let given = std::cell::RefCell::new(Vec::new());
    for _ in 0..2 {
        ci_notes::deliver(&run.fx.daemon.project, "k1", &mut delivered, |body| {
            given.borrow_mut().push(body);
            async { Ok(()) }
        })
        .await
        .unwrap();
    }
    assert_eq!(*given.borrow(), [NOTE]);
}

#[tokio::test]
async fn hu32_with_the_switch_off_no_note_is_offered() {
    let (mut run, id) = running().await;
    let (nodes, _) = run.ci_nodes().await;
    assert_eq!(nodes[0]["takes_notes"], false);
    let refused = run
        .user
        .call(
            "message.send",
            json!({"to": id, "kind": "note", "body": NOTE, "replyTo": null}),
        )
        .await;
    assert!(!refused["error"].is_null(), "{refused}");
    assert_eq!(notes_on_origin(&run), "");

    switch(&run, true);
    let (nodes, _) = run.ci_nodes().await;
    assert_eq!(nodes[0]["takes_notes"], true);
}
