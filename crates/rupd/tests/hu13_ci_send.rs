use crate::fake_github;
use contracts::ci::{CiExtension, CiPayload, CiTodo};
use fake_github::{FakeGithub, git};
use rupd::github_send::Sender;
use serde_json::json;

const SECRET: &str = "the todo text only the payload may hold";

fn payload(run_key: &str, hold: &str) -> CiPayload {
    CiPayload {
        run_key: run_key.into(),
        hold: hold.into(),
        todo: CiTodo {
            id: 7,
            title: SECRET.into(),
            body: "body".into(),
            change: 2,
            comments: Vec::new(),
        },
        pads: Vec::new(),
        step: "build".into(),
        branch: "hum/todo-7".into(),
        extension: CiExtension {
            dir: String::new(),
            name: "hum".into(),
            grants: Vec::new(),
        },
        settings: json!({}),
        retries: 0,
        answer: Some("yes".into()),
        resume_of: None,
        base: None,
    }
}

fn sender(fake: &FakeGithub, data: &std::path::Path) -> Sender {
    Sender::open(data, fake.project(), fake.gh().into()).unwrap()
}

fn origin_ref(fake: &FakeGithub, name: &str) -> String {
    let done = std::process::Command::new("git")
        .args(["--git-dir"])
        .arg(fake.origin())
        .args(["rev-parse", "--verify", "-q", name])
        .output()
        .unwrap();
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

fn gh_calls(fake: &FakeGithub, verb: &str) -> Vec<String> {
    fake.calls()
        .into_iter()
        .filter(|call| call.starts_with(verb))
        .collect()
}

#[tokio::test]
async fn hu13_a_start_pushes_the_payload_then_dispatches_with_only_the_key() {
    let (fake, data) = (FakeGithub::new(), tempfile::tempdir().unwrap());
    let sender = sender(&fake, data.path());
    sender.owe_start(&payload("k1", "h1")).unwrap();
    assert!(fake.calls().is_empty(), "saved, not yet sent");
    sender.send_owed().await.unwrap();

    let pushed = git(
        &fake.project(),
        &["fetch", "-q", "origin", "refs/roundup/inbox/k1"],
    );
    let _ = pushed;
    let shown = git(&fake.project(), &["show", "FETCH_HEAD:payload.json"]);
    let seen: CiPayload = serde_json::from_str(&shown).unwrap();
    assert_eq!(seen, payload("k1", "h1"));
    assert_eq!(
        gh_calls(&fake, "workflow"),
        ["workflow run roundup-ci.yml -f run=k1"]
    );
    assert!(
        fake.calls().iter().all(|call| !call.contains(SECRET)),
        "the dispatch carries no Todo text"
    );
}

#[tokio::test]
async fn hu13_stop_pushes_the_stop_ref_then_cancels_the_run() {
    let (fake, data) = (FakeGithub::new(), tempfile::tempdir().unwrap());
    let sender = sender(&fake, data.path());
    sender.owe_start(&payload("k1", "h1")).unwrap();
    sender.send_owed().await.unwrap();
    rusqlite::Connection::open(data.path().join("project.db"))
        .unwrap()
        .execute("UPDATE ci_run SET run_id = '777' WHERE run_key = 'k1'", [])
        .unwrap();

    assert_eq!(sender.owe_stop_of_todo(7).unwrap(), 1);
    assert_eq!(
        sender.owe_stop_of_todo(7).unwrap(),
        0,
        "a hold is stopped once"
    );
    assert_eq!(origin_ref(&fake, "refs/roundup/stop/h1"), "");
    sender.send_owed().await.unwrap();
    assert!(!origin_ref(&fake, "refs/roundup/stop/h1").is_empty());
    assert_eq!(gh_calls(&fake, "run cancel"), ["run cancel 777"]);
}

#[tokio::test]
async fn hu13_a_stop_with_no_report_yet_pushes_the_ref_and_cancels_nothing() {
    let (fake, data) = (FakeGithub::new(), tempfile::tempdir().unwrap());
    let sender = sender(&fake, data.path());
    sender.owe_start(&payload("k1", "h1")).unwrap();
    sender.send_owed().await.unwrap();
    assert_eq!(sender.owe_stop_of_hold("h1").unwrap(), 1);
    sender.send_owed().await.unwrap();
    assert!(!origin_ref(&fake, "refs/roundup/stop/h1").is_empty());
    assert!(gh_calls(&fake, "run cancel").is_empty());
}

#[test]
fn hu13_a_stop_is_owed_while_another_part_of_the_daemon_writes() {
    let (fake, data) = (FakeGithub::new(), tempfile::tempdir().unwrap());
    let sender = sender(&fake, data.path());
    sender.owe_start(&payload("k1", "h1")).unwrap();
    let other = storage::connect(data.path()).unwrap();
    other
        .execute_batch("BEGIN IMMEDIATE; UPDATE ci_run SET repo = 'r'")
        .unwrap();

    let owed = std::thread::scope(|threads| {
        let stop = threads.spawn(|| sender.owe_stop_of_hold("h1"));
        std::thread::sleep(std::time::Duration::from_millis(200));
        other.execute_batch("COMMIT").unwrap();
        stop.join().unwrap()
    });

    assert_eq!(owed.unwrap(), 1);
}

#[tokio::test]
async fn hu13_an_owed_send_survives_a_quit() {
    let (fake, data) = (FakeGithub::new(), tempfile::tempdir().unwrap());
    sender(&fake, data.path())
        .owe_start(&payload("k1", "h1"))
        .unwrap();
    assert!(fake.calls().is_empty(), "rupd quit before it sent");

    let reopened = sender(&fake, data.path());
    reopened.send_owed().await.unwrap();
    assert_eq!(gh_calls(&fake, "workflow").len(), 1);
    reopened.send_owed().await.unwrap();
    sender(&fake, data.path()).send_owed().await.unwrap();
    assert_eq!(gh_calls(&fake, "workflow").len(), 1, "sent once");

    let again = sender(&fake, data.path());
    again.owe_start(&payload("k2", "h2")).unwrap();
    fake.push_reports(
        "k2",
        "a",
        &[fake_github::report(
            "h2",
            "k2",
            "a",
            1,
            json!({"type": "step_done"}),
        )],
    );
    again.send_owed().await.unwrap();
    assert_eq!(
        gh_calls(&fake, "workflow").len(),
        1,
        "a start whose run already reported is not dispatched again"
    );
}
