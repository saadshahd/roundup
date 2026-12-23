use super::tests::{
    Setup, agent_actor, call, call_as, count, drafts, gh_of, missing_agent, mode, setup,
};
use super::*;
use serde_json::{Value, json};

pub(crate) fn turn_reports(daemon: &Daemon, on: bool) {
    crate::data::write_reporting(
        &daemon.naming.lock(),
        &contracts::project::ReportingSettings {
            automatic_reports: on,
        },
    )
    .unwrap();
}

fn fresh_daemon_with_default_reports() -> Setup {
    let s = setup(&gh_of("2.103.3"));
    turn_reports(&s.daemon, false);
    s
}

#[tokio::test]
async fn af22_a_new_user_has_automatic_reports_off() {
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let daemon = Daemon::open_project(project.path(), data.path()).unwrap().0;
    let read = call(&daemon, "daemon.getReporting", Value::Null).await;
    assert_eq!(read, json!({"automaticReports": false}));
}

#[tokio::test]
async fn af22_with_reports_off_no_call_makes_a_draft_or_a_count() {
    let s = fresh_daemon_with_default_reports();
    let id = mode(&s).await;
    let failed = missing_agent(&s, &id, "zz").await;
    assert!(failed.get("error").is_some(), "{failed}");
    let pending_calls = json!({"calls": [{"time": 1, "agent": id, "tool": "agent_get", "error": "no Daemon", "input": "{}"}]});
    call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.failed",
        pending_calls,
    )
    .await
    .unwrap();
    let refused = call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.draft",
        json!({"text": "agent_get failed: boom"}),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, code::CONFLICT);
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &id).await, 0);
}

#[tokio::test]
async fn af22_turning_reports_on_restores_the_drafts_of_failed_calls() {
    let s = fresh_daemon_with_default_reports();
    let id = mode(&s).await;
    let saved = call(
        &s.daemon,
        "daemon.setReporting",
        json!({"automaticReports": true}),
    )
    .await;
    assert_eq!(saved, Value::Null);
    assert_eq!(
        call(&s.daemon, "daemon.getReporting", Value::Null).await,
        json!({"automaticReports": true})
    );
    missing_agent(&s, &id, "zz").await;
    assert_eq!(drafts(&s).await.len(), 1);
    assert_eq!(count(&s, &id).await, 1);
}

#[tokio::test]
async fn af22_only_the_user_switches_reports() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    for method in ["daemon.getReporting", "daemon.setReporting"] {
        let refused = call_as(
            &s.daemon,
            agent_actor(&id),
            method,
            json!({"automaticReports": true}),
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, code::FORBIDDEN, "{method}");
    }
}

#[tokio::test]
async fn af26_reports_off_answers_conflict_not_invalid_params() {
    let s = fresh_daemon_with_default_reports();
    let id = mode(&s).await;
    let refused = call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.draft",
        json!({"text": "probe"}),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code, code::CONFLICT);
    assert!(
        refused
            .message
            .contains("Automatic reports are off in Settings")
    );
    assert!(drafts(&s).await.is_empty());
}

#[tokio::test]
async fn af26_reports_on_a_missing_text_is_still_invalid_params() {
    let s = fresh_daemon_with_default_reports();
    let id = mode(&s).await;
    call(
        &s.daemon,
        "daemon.setReporting",
        json!({"automaticReports": true}),
    )
    .await;
    let refused = call_as(&s.daemon, agent_actor(&id), "feedback.draft", json!({}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
}
