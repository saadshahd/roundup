#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "support/fake_github.rs"]
mod fake_github;

use contracts::ci::{CiExtension, CiKind, CiPayload, CiReport, CiTodo};
use fake_github::{FakeGithub, git, report};
use rupd::ci::{After, after};
use serde_json::json;

fn payload(run_key: &str, cap: u64) -> CiPayload {
    CiPayload {
        run_key: run_key.into(),
        hold: "h1".into(),
        todo: CiTodo {
            id: 7,
            title: "secret title".into(),
            body: "secret body".into(),
            change: 2,
            comments: Vec::new(),
        },
        pads: vec![],
        step: "build".into(),
        branch: "b".into(),
        extension: CiExtension {
            dir: String::new(),
            name: "x".into(),
            grants: vec![],
        },
        settings: json!({ "ciRetryCap": cap }),
        retries: 0,
        answer: None,
        resume_of: None,
        base: None,
    }
}

fn cut_off(fake: &FakeGithub, run_key: &str, cap: u64) {
    let text = serde_json::to_string(&payload(run_key, cap)).unwrap();
    fake.push_ref(
        &format!("refs/roundup/inbox/{run_key}"),
        Some(("payload.json", &text)),
    );
    fake.set_run("100", "cancelled", run_key);
}

fn dispatches(fake: &FakeGithub) -> Vec<String> {
    fake.calls()
        .into_iter()
        .filter(|call| call.starts_with("workflow run"))
        .collect()
}

async fn judge(fake: &FakeGithub) -> After {
    after(fake.gh().as_os_str(), &fake.project(), "100")
        .await
        .unwrap()
}

#[tokio::test]
async fn hu20b_a_cut_off_run_dispatches_a_resume() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk", 3);
    fake.push_reports(
        "rk",
        "a",
        &[report("h1", "rk", "a", 1, json!({"type": "step_done"}))],
    );

    assert_eq!(judge(&fake).await, After::Resumed("rk-r1".into()));

    assert_eq!(
        dispatches(&fake),
        ["workflow run roundup-ci.yml -f run=rk-r1"]
    );
    let sent = git(
        &fake.origin(),
        &["show", "refs/roundup/inbox/rk-r1:payload.json"],
    );
    let sent: CiPayload = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent.run_key, "rk-r1");
    assert_eq!(sent.resume_of.as_deref(), Some("rk"));
    assert_eq!(sent.retries, 1);
    assert!(
        fake.calls().iter().all(|call| !call.contains("secret")),
        "no Todo text reaches gh"
    );

    fake.set_run("100", "success", "rk");
    assert_eq!(judge(&fake).await, After::NotCutOff);
    assert_eq!(
        dispatches(&fake).len(),
        1,
        "a run that succeeded resumes nothing"
    );

    cut_off(&fake, "rk", 3);
    fake.push_reports(
        "rk",
        "a",
        &[report("h1", "rk", "a", 2, json!({"type": "landed"}))],
    );
    assert_eq!(judge(&fake).await, After::NotCutOff);
    assert_eq!(dispatches(&fake).len(), 1, "a landed run resumes nothing");
}

#[tokio::test]
async fn hu20b_resumes_stop_at_the_retry_cap() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk-r1", 2);
    assert_eq!(judge(&fake).await, After::Resumed("rk-r2".into()));

    cut_off(&fake, "rk-r2", 2);
    assert_eq!(judge(&fake).await, After::Capped);

    assert_eq!(
        dispatches(&fake).len(),
        1,
        "only the second resume went out"
    );
}

#[tokio::test]
async fn hu20b_a_stop_ref_resumes_nothing() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk", 3);
    fake.push_ref("refs/roundup/stop/h1", None);

    assert_eq!(judge(&fake).await, After::NotCutOff);

    assert!(dispatches(&fake).is_empty());
}

#[tokio::test]
async fn hu20b_past_the_cap_the_run_reports_capped() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk-r3", 3);

    assert_eq!(judge(&fake).await, After::Capped);

    let lanes = git(
        &fake.origin(),
        &["for-each-ref", "--format=%(refname)", "refs/roundup/runs/"],
    );
    assert_eq!(lanes.lines().count(), 1, "{lanes}");
    let text = git(
        &fake.origin(),
        &["show", &format!("{}:reports.jsonl", lanes.trim())],
    );
    let reports: Vec<CiReport> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].hold, "h1");
    assert_eq!(reports[0].kind, CiKind::Capped);

    assert_eq!(
        judge(&fake).await,
        After::NotCutOff,
        "the capped report ends the run's work"
    );
    assert!(dispatches(&fake).is_empty());
}

#[tokio::test]
async fn hu20c_a_second_after_for_the_same_run_dispatches_nothing() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk", 3);

    assert_eq!(judge(&fake).await, After::Resumed("rk-r1".into()));
    assert_eq!(judge(&fake).await, After::Resumed("rk-r1".into()));

    assert_eq!(
        dispatches(&fake),
        ["workflow run roundup-ci.yml -f run=rk-r1"]
    );
}

#[tokio::test]
async fn hu20d_a_failed_dispatch_leaves_no_inbox_ref() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk", 3);
    fake.fail_next_dispatch();

    let failed = after(fake.gh().as_os_str(), &fake.project(), "100").await;

    assert!(
        failed
            .unwrap_err()
            .to_string()
            .contains("the resume could not be dispatched")
    );
    assert_eq!(
        git(
            &fake.origin(),
            &["for-each-ref", "refs/roundup/inbox/rk-r1"]
        ),
        ""
    );
}

#[tokio::test]
async fn hu20d_a_retry_after_a_failed_dispatch_dispatches_the_resume() {
    let fake = FakeGithub::new();
    cut_off(&fake, "rk", 3);
    fake.fail_next_dispatch();
    let _ = after(fake.gh().as_os_str(), &fake.project(), "100").await;

    assert_eq!(judge(&fake).await, After::Resumed("rk-r1".into()));

    assert_eq!(dispatches(&fake).len(), 2, "the failed call and the retry");
    assert!(
        !git(
            &fake.origin(),
            &["for-each-ref", "refs/roundup/inbox/rk-r1"]
        )
        .is_empty()
    );
}
