use super::tests::{
    Setup, agent_actor, call, call_as, count, drafts, gh_of, missing_agent, mode, named_mode, note,
    reopened, save, setup,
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

#[tokio::test]
async fn af9_engine_and_model_are_recorded_on_calls_notes_and_pending_calls() {
    let mut s = setup(&gh_of("2.103.3"));
    let claude = named_mode(&s, "claude-worker").await;
    let codex = named_mode(&s, "codex-worker").await;
    {
        let db = rusqlite::Connection::open(s.daemon.data_dir.join("project.db")).unwrap();
        db.execute(
            "UPDATE nodes SET engine = 'claude', model = 'claude-opus-4-7' WHERE id = ?1",
            [&claude],
        )
        .unwrap();
        db.execute(
            "UPDATE nodes SET engine = 'codex', model = 'gpt-5.4' WHERE id = ?1",
            [&codex],
        )
        .unwrap();
    }
    missing_agent(&s, &claude, "zz1").await;
    missing_agent(&s, &codex, "zz2").await;
    save(
        &s,
        &codex,
        note(&codex, "same failure on codex", Some("agent.servers")),
    )
    .await;
    let handed = json!({"calls": [{
        "time": 1000,
        "agent": claude,
        "tool": "agent_get",
        "error": "no Daemon",
        "input": "{}",
        "engine": "agy",
        "model": "gemini-3.0-pro"
    }]});
    call_as(&s.daemon, agent_actor(&claude), "feedback.failed", handed)
        .await
        .unwrap();

    reopened(&mut s);
    let all = drafts(&s).await;
    assert_eq!(all.len(), 2);

    let servers = all.iter().find(|d| d["tool"] == "agent.servers").unwrap();
    let calls = servers["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["engine"], "claude");
    assert_eq!(calls[0]["model"], "claude-opus-4-7");
    assert_eq!(calls[1]["engine"], "codex");
    assert_eq!(calls[1]["model"], "gpt-5.4");
    assert_eq!(servers["notes"][0]["engine"], "codex");
    assert_eq!(servers["notes"][0]["model"], "gpt-5.4");

    let pending = all.iter().find(|d| d["tool"] == "agent_get").unwrap();
    assert_eq!(pending["calls"][0]["engine"], "agy");
    assert_eq!(pending["calls"][0]["model"], "gemini-3.0-pro");

    let id = servers["id"].as_str().unwrap().to_owned();
    let pending_id = pending["id"].as_str().unwrap().to_owned();
    call(&s.daemon, "feedback.draftDrop", json!({"draft": id})).await;
    call(&s.daemon, "feedback.draftRestore", json!({"draft": id})).await;
    let merged = call(
        &s.daemon,
        "feedback.draftMerge",
        json!({"drafts": [id, pending_id]}),
    )
    .await;
    let engines: Vec<_> = merged["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["engine"].as_str(), c["model"].as_str()))
        .collect();
    assert!(engines.contains(&(Some("claude"), Some("claude-opus-4-7"))));
    assert!(engines.contains(&(Some("codex"), Some("gpt-5.4"))));
    assert!(engines.contains(&(Some("agy"), Some("gemini-3.0-pro"))));
    assert_eq!(merged["notes"][0]["engine"], "codex");
    assert_eq!(merged["notes"][0]["model"], "gpt-5.4");
}

#[tokio::test]
async fn af29_a_held_call_carries_the_engine_and_model_of_its_agent() {
    let s = setup(&gh_of("2.103.3"));
    let id = named_mode(&s, "held-worker").await;
    {
        let db = rusqlite::Connection::open(s.daemon.data_dir.join("project.db")).unwrap();
        db.execute(
            "UPDATE nodes SET engine = 'claude', model = 'claude-opus-4-7' WHERE id = ?1",
            [&id],
        )
        .unwrap();
    }
    let handed = json!({"calls": [
        {"time": 1, "agent": id, "tool": "agent_get", "error": "no Daemon", "input": "{}"},
        {"time": 2, "agent": id, "tool": "agent_get", "error": "no Daemon", "input": "{}", "engine": "agy", "model": "gemini-3.0-pro"}
    ]});
    call_as(&s.daemon, agent_actor(&id), "feedback.failed", handed)
        .await
        .unwrap();
    let all = drafts(&s).await;
    let calls = all[0]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0]["engine"], "claude");
    assert_eq!(calls[0]["model"], "claude-opus-4-7");
    assert_eq!(calls[1]["engine"], "agy");
    assert_eq!(calls[1]["model"], "gemini-3.0-pro");
}

#[tokio::test]
async fn af29_a_held_call_from_a_removed_agent_carries_neither() {
    let s = setup(&gh_of("2.103.3"));
    let id = named_mode(&s, "caller").await;
    let handed = json!({"calls": [
        {"time": 1, "agent": "agent-9999", "tool": "agent_get", "error": "no Daemon", "input": "{}"}
    ]});
    call_as(&s.daemon, agent_actor(&id), "feedback.failed", handed)
        .await
        .unwrap();
    let all = drafts(&s).await;
    let call = &all[0]["calls"][0];
    assert!(call.get("engine").is_none_or(Value::is_null), "{call}");
    assert!(call.get("model").is_none_or(Value::is_null), "{call}");
}
