use super::reports_tests::turn_reports;
use super::*;
use crate::github::tests::{FAKE, fake_gh};
use crate::machines::Core;
use contracts::Actor;
use serde_json::{Value, json};

const VERSIONS: &str = "roundup 1.0 (abc123) · herdr-core 0.1.20 · macOS 26.1";
const DIAGNOSTICS: &str = "- Agents running: 0\n\nRecent rupd log:\n```text\n(no lines)\n```\n";

fn filed_body(text: &str) -> String {
    format!(
        "## What happened\n{text}\n\n## Done when\nThe behaviour above no longer happens; a scenario and a test name it.\n\n## Diagnostics\n- {VERSIONS}\n{DIAGNOSTICS}",
    )
}

pub(crate) struct Setup {
    bin: tempfile::TempDir,
    _data: tempfile::TempDir,
    pub(crate) daemon: Daemon,
    _project: tempfile::TempDir,
}

pub(crate) fn gh_of(version: &str) -> String {
    format!(
        r#"case "$1" in
--version) echo "gh version {version} (2026-11-05)";;
auth) echo "Logged in";;
*) echo https://github.com/o/r/issues/7300;;
esac"#
    )
}

pub(crate) fn setup(body: &str) -> Setup {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), body)));
    let mut daemon = Daemon::open_project(project.path(), data.path()).unwrap().0;
    turn_reports(&daemon, true);
    daemon.machine_core = Core::new(|| Box::pin(async { Err(herdr::Error::Missing) }));
    Setup {
        bin,
        _data: data,
        daemon,
        _project: project,
    }
}

pub(crate) async fn call_as(
    daemon: &Daemon,
    actor: Actor,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    daemon.route(&mut conn, method, params).await
}

pub(crate) async fn call(daemon: &Daemon, method: &str, params: Value) -> Value {
    call_as(daemon, Actor::user(), method, params)
        .await
        .unwrap()
}

fn send(text: &str) -> Value {
    json!({"text": text, "versions": VERSIONS, "diagnostics": DIAGNOSTICS})
}

fn argv(s: &Setup) -> Vec<String> {
    std::fs::read_to_string(s.bin.path().join("gh.argv"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn creates(s: &Setup) -> Vec<String> {
    argv(s)
        .into_iter()
        .filter(|line| line.starts_with("issue create"))
        .collect()
}

#[tokio::test]
async fn u7210c_send_runs_one_issue_create_with_the_work_order_body_on_stdin() {
    let s = setup(&gh_of("2.103.3"));
    let filed = call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
    assert_eq!(
        filed,
        json!({"number": 7300, "url": "https://github.com/o/r/issues/7300"})
    );
    let creates = creates(&s);
    assert_eq!(creates.len(), 1);
    assert_eq!(
        creates[0],
        "issue create --repo saadshahd/roundup --title the Rail jumps --body-file -"
    );
    let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert_eq!(stdin, filed_body("the Rail jumps"));
}

#[tokio::test]
async fn u7210c_the_title_is_the_first_line_cut_to_70_characters() {
    let s = setup(&gh_of("2.103.3"));
    let long = format!("\n  hello  \n{}", "x".repeat(80));
    call(&s.daemon, "feedback.send", send(&long)).await;
    let cut = format!("{}\nsecond", "y".repeat(80));
    call(&s.daemon, "feedback.send", send(&cut)).await;
    let creates = creates(&s);
    assert!(creates[0].contains("--title hello --body-file -"));
    assert!(creates[1].contains(&format!("--title {} --body-file -", "y".repeat(70))));
    let blank = call_as(&s.daemon, Actor::user(), "feedback.send", send(" \n "))
        .await
        .unwrap_err();
    assert_eq!(blank.code, code::INVALID_PARAMS);
    assert_eq!(argv(&s).len(), 2, "a blank text runs no gh");
}

#[tokio::test]
async fn fb11_the_filed_body_holds_the_diagnostics_and_the_log_is_redacted() {
    let s = setup(&gh_of("2.103.3"));
    let log = "t INFO a one\nt INFO b /Users/dev/secret ghp_abc123 Bearer abc.def\n";
    let root = s.daemon.data_dir.ancestors().nth(2).unwrap().to_owned();
    std::fs::write(root.join("rupd.log"), log).unwrap();
    let check = call(&s.daemon, "feedback.check", json!(null)).await;
    let diagnostics = check["diagnostics"].as_str().unwrap();
    assert!(diagnostics.starts_with("- Agents running: 0\n"));
    assert!(diagnostics.contains("t INFO a one\nt INFO b ~/secret [redacted] Bearer [redacted]\n"));
    assert!(!diagnostics.contains("ghp_abc123") && !diagnostics.contains("abc.def"));
}

#[test]
fn fb11_the_log_tail_keeps_only_the_newest_lines() {
    let log: String = (0..100).map(|n| format!("line {n}\n")).collect();
    let tail = log_tail(&log);
    assert_eq!((tail.len(), tail[0].as_str()), (LOG_LINES, "line 70"));
}

#[tokio::test]
async fn u7210c_a_failure_names_gh_with_its_first_stderr_line() {
    let s = setup(
        r#"case "$1" in --version) echo "gh version 2.103.3";; *) echo 'HTTP 401: Bad credentials' >&2; echo second >&2; exit 1;; esac"#,
    );
    let err = call_as(
        &s.daemon,
        Actor::user(),
        "feedback.send",
        send("the Rail jumps"),
    )
    .await
    .unwrap_err();
    assert_eq!(err.message, "gh: HTTP 401: Bad credentials");
}

#[tokio::test]
async fn u7210c_no_token_variable_is_set_or_read() {
    let s = setup(&format!("env > \"$0.env\"; {}", gh_of("2.103.3")));
    call(&s.daemon, "feedback.send", send("the Rail jumps")).await;
    let env = std::fs::read_to_string(s.bin.path().join("gh.env")).unwrap();
    for name in ["GH_TOKEN", "GITHUB_TOKEN"] {
        let seen = env.lines().any(|l| l.starts_with(&format!("{name}=")));
        assert_eq!(
            seen,
            std::env::var_os(name).is_some(),
            "{name} is the Daemon's own"
        );
    }
    let body = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert!(!body.contains("GH_TOKEN=") && !body.contains("GITHUB_TOKEN="));
}

#[tokio::test]
async fn u7210c_an_agent_is_forbidden() {
    let s = setup(&gh_of("2.103.3"));
    let agent = || Actor {
        kind: ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    for (method, params) in [
        ("feedback.send", send("the Rail jumps")),
        ("feedback.check", json!(null)),
    ] {
        let err = call_as(&s.daemon, agent(), method, params)
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN);
    }
    assert!(argv(&s).is_empty());
}

#[tokio::test]
async fn u7210e_check_names_a_missing_gh_a_signed_out_gh_and_a_ready_one() {
    let s = setup(&gh_of("2.103.3"));
    let ready = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(ready["gh"], json!("ready"));
    assert_eq!(argv(&s), ["--version", "auth status"], "no token is read");

    let s = setup(
        r#"case "$1" in --version) echo "gh version 2.102.0";; *) echo 'You are not logged into any GitHub hosts.' >&2; exit 1;; esac"#,
    );
    let out = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(out["gh"], json!("signed-out"));

    let s = setup("exit 0");
    FAKE.with(|f| *f.borrow_mut() = Some("/nonexistent/gh".into()));
    let missing = call(&s.daemon, "feedback.check", json!(null)).await;
    assert_eq!(missing["gh"], json!("missing"));
}

pub(crate) fn agent_actor(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

pub(crate) async fn mode(s: &Setup) -> String {
    let node = call(
        &s.daemon,
        "agent.createMode",
        json!({"name": "reporter", "prompt": "p"}),
    )
    .await;
    node["id"].as_str().unwrap().to_owned()
}

pub(crate) async fn count(s: &Setup, id: &str) -> u64 {
    let tree = call(&s.daemon, "rail.tree", json!(null)).await;
    tree.as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()["feedback_drafts"]
        .as_u64()
        .unwrap()
}

async fn fail(s: &Setup, agent: Actor, method: &str, params: Value) -> Value {
    let (events, _) = tokio::sync::mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: agent,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    let line = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let frame = s
        .daemon
        .dispatch(&mut conn, &line.to_string(), None)
        .await
        .unwrap();
    match frame {
        crate::connection::Frame::Value(value) => value,
        crate::connection::Frame::Json(text) => serde_json::from_str(&text).unwrap(),
        _ => panic!("a reply frame"),
    }
}

pub(crate) async fn drafts(s: &Setup) -> Vec<Value> {
    call(&s.daemon, "feedback.drafts", json!({}))
        .await
        .as_array()
        .unwrap()
        .clone()
}

fn reopened(s: &mut Setup) {
    let fresh = Daemon::open_project(s._project.path(), s._data.path())
        .unwrap()
        .0;
    s.daemon = fresh;
}

fn note(agent: &str, text: &str, tool: Option<&str>) -> Value {
    let mut p = json!({"text": text});
    if let Some(tool) = tool {
        p["tool"] = json!(tool);
    }
    let _ = agent;
    p
}

async fn save(s: &Setup, agent: &str, params: Value) -> Value {
    call_as(&s.daemon, agent_actor(agent), "feedback.draft", params)
        .await
        .unwrap()
}

pub(crate) async fn missing_agent(s: &Setup, agent: &str, id: &str) -> Value {
    fail(s, agent_actor(agent), "agent.dir", json!({"id": id})).await
}

#[tokio::test]
async fn af1_a_draft_call_saves_one_draft_and_flags_the_rail_node() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    assert_eq!(count(&s, &id).await, 0);
    let drafted = save(
        &s,
        &id,
        json!({"text": "terminal_open failed: boom", "issue": 12}),
    )
    .await;
    assert_eq!(count(&s, &id).await, 1);
    let draft = call(&s.daemon, "feedback.draftGet", drafted).await;
    assert_eq!(draft["text"], "terminal_open failed: boom");
    assert_eq!(draft["issue"], 12);
    assert_eq!(draft["notes"][0]["agent"], id);
    assert!(argv(&s).is_empty(), "nothing reaches GitHub before Send");
}

#[tokio::test]
async fn af1_a_blank_text_is_invalid() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let err = call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.draft",
        json!({"text": " \n "}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(count(&s, &id).await, 0);
    let from_user = call_as(
        &s.daemon,
        Actor::user(),
        "feedback.draft",
        json!({"text": "x"}),
    )
    .await
    .unwrap_err();
    assert_eq!(from_user.code, code::INVALID_PARAMS);
}

#[tokio::test]
async fn af1_an_agent_is_forbidden_feedback_send() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let err = call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.send",
        send("the Rail jumps"),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    assert!(argv(&s).is_empty());
}

#[tokio::test]
async fn af2_a_draft_raises_no_dialog_toast_or_notification() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let tree_before = call(&s.daemon, "rail.tree", json!(null)).await;
    let messages_before = call(&s.daemon, "message.list", json!({})).await;
    save(&s, &id, json!({"text": "boom"})).await;
    let mut tree_after = call(&s.daemon, "rail.tree", json!(null)).await;
    for node in tree_after.as_array_mut().unwrap() {
        if node["id"] == id {
            assert_eq!(node["feedback_drafts"], json!(1));
            node["feedback_drafts"] = json!(0);
        }
    }
    assert_eq!(tree_after, tree_before, "only the count moves");
    assert_eq!(
        call(&s.daemon, "message.list", json!({})).await,
        messages_before,
        "no Door Message"
    );
}

#[tokio::test]
async fn af2_removing_the_agent_removes_its_draft() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let drafted = save(&s, &id, json!({"text": "boom"})).await;
    call(&s.daemon, "rail.remove", json!({"id": id})).await;
    let draft = call(&s.daemon, "feedback.draftGet", drafted.clone()).await;
    assert_eq!(draft, json!(null));
    call(&s.daemon, "feedback.draftDiscard", drafted).await;
}

#[tokio::test]
async fn af9_a_failed_call_adds_a_call_to_a_draft_with_no_agent_action() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let reply = missing_agent(&s, &id, "zz").await;
    assert!(reply.get("error").is_some(), "{reply}");
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["tool"], "agent.dir");
    let calls = all[0]["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["agent"], id);
    assert!(calls[0]["error"].as_str().unwrap().contains("not found"));
    assert!(
        all[0]["text"]
            .as_str()
            .unwrap()
            .starts_with("agent.dir failed")
    );
    assert_eq!(count(&s, &id).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn af9_a_call_failing_under_a_locked_database_answers_at_once_and_records_after() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let mut events = s.daemon.bus.subscribe();
    let writer = rusqlite::Connection::open(s.daemon.data_dir.join("project.db")).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let reply = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        missing_agent(&s, &id, "zz"),
    )
    .await
    .expect("the failed call's answer waited on the other write");
    assert!(reply.get("error").is_some(), "{reply}");
    writer.execute_batch("COMMIT").unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !matches!(
            events.recv().await.unwrap().data,
            contracts::EventData::FeedbackDrafted { .. }
        ) {}
    })
    .await
    .expect("the failed call was never recorded");
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["calls"][0]["agent"], id);
}

#[tokio::test]
async fn af9_the_same_shape_shares_one_key_and_another_code_does_not() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz1").await;
    missing_agent(&s, &id, "zz2").await;
    assert_eq!(drafts(&s).await.len(), 1);
    assert_eq!(drafts(&s).await[0]["calls"].as_array().unwrap().len(), 2);
    let other = fail(&s, agent_actor(&id), "agent.dir", json!({})).await;
    assert_eq!(other["error"]["code"], code::INVALID_PARAMS);
    let other_tool = fail(&s, agent_actor(&id), "agent.stop", json!({"id": "zz1"})).await;
    assert!(other_tool.get("error").is_some());
    assert_eq!(drafts(&s).await.len(), 3);
    assert_eq!(count(&s, &id).await, 3);
}

#[tokio::test]
async fn af9_an_app_call_and_a_feedback_call_never_record() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let app = fail(&s, Actor::user(), "agent.dir", json!({"id": "zz"})).await;
    assert!(app.get("error").is_some());
    let blank = fail(&s, agent_actor(&id), "feedback.draft", json!({"text": " "})).await;
    assert!(blank.get("error").is_some());
    let forbidden = fail(&s, agent_actor(&id), "feedback.send", send("x")).await;
    assert!(forbidden.get("error").is_some());
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &id).await, 0);
}

#[tokio::test]
async fn af9_every_engine_failure_is_recorded() {
    let s = setup(&gh_of("2.103.3"));
    let mut ids = Vec::new();
    for name in ["claude", "codex", "pi"] {
        let node = call(
            &s.daemon,
            "agent.createMode",
            json!({"name": name, "prompt": "p"}),
        )
        .await;
        ids.push(node["id"].as_str().unwrap().to_owned());
    }
    for id in &ids {
        missing_agent(&s, id, "zz").await;
    }
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["calls"].as_array().unwrap().len(), 3);
    for id in &ids {
        assert_eq!(count(&s, id).await, 1);
    }
}

#[tokio::test]
async fn af9_a_call_holds_no_output_log_or_path() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let sent = json!({"id": "zz", "extra": "x"});
    fail(&s, agent_actor(&id), "agent.dir", sent.clone()).await;
    let all = drafts(&s).await;
    let call = &all[0]["calls"][0];
    assert_eq!(call["input"], json!(sent.to_string()));
    assert_eq!(call["agent"], id);
}

#[tokio::test]
async fn af9_an_input_over_16_kib_keeps_its_first_16_kib_and_marks_the_rest() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let sent = json!({"id": "zz", "extra": "x".repeat(20_000)});
    fail(&s, agent_actor(&id), "agent.dir", sent.clone()).await;
    let input = drafts(&s).await[0]["calls"][0]["input"]
        .as_str()
        .unwrap()
        .to_owned();
    let whole = sent.to_string();
    assert_eq!(input, format!("{}… more bytes", &whole[..16 * 1024]));
}

#[tokio::test]
async fn af10_a_call_with_a_matching_tool_adds_a_note() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let before = drafts(&s).await;
    let drafted = save(&s, &id, note(&id, "I was fetching it", Some("agent.dir"))).await;
    assert_eq!(drafted["draft"], before[0]["id"]);
    let after = drafts(&s).await;
    assert_eq!(after.len(), 1);
    assert_eq!(after[0]["text"], before[0]["text"]);
    assert_eq!(after[0]["calls"], before[0]["calls"]);
    assert_eq!(after[0]["notes"][0]["text"], "I was fetching it");
    assert_eq!(after[0]["notes"][0]["agent"], id);
}

#[tokio::test]
async fn af10_a_call_without_a_match_makes_a_new_draft() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let none = save(&s, &id, note(&id, "a wish", None)).await;
    let unmatched = save(&s, &id, note(&id, "other", Some("pad.read"))).await;
    assert_ne!(none, unmatched);
    let all = drafts(&s).await;
    assert_eq!(all.len(), 3);
    assert_eq!(all[0]["text"], "other");
    assert_eq!(all[1]["text"], "a wish");
}

#[tokio::test]
async fn af10_a_draft_call_never_removes_or_replaces_a_draft() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    save(&s, &id, note(&id, "one", None)).await;
    let before = drafts(&s).await;
    save(&s, &id, note(&id, "two", None)).await;
    save(&s, &id, note(&id, "three", Some("agent.dir"))).await;
    let after = drafts(&s).await;
    assert_eq!(after.len(), before.len() + 1);
    for old in &before {
        let now = after.iter().find(|d| d["id"] == old["id"]).unwrap();
        assert_eq!(now["text"], old["text"]);
        assert!(now["notes"].as_array().unwrap().len() >= old["notes"].as_array().unwrap().len());
        assert_eq!(now["calls"], old["calls"]);
    }
}

#[tokio::test]
async fn af10_a_blank_text_is_invalid_and_changes_nothing() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let before = drafts(&s).await;
    let err = call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.draft",
        json!({"text": "  ", "tool": "agent.dir"}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(drafts(&s).await, before);
}

async fn two_agents_on_one_draft(s: &Setup) -> (String, String, String) {
    let a = mode(s).await;
    let b = call(
        &s.daemon,
        "agent.createMode",
        json!({"name": "second", "prompt": "p"}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    missing_agent(s, &a, "zz").await;
    missing_agent(s, &b, "zz").await;
    let draft = drafts(s).await[0]["id"].as_str().unwrap().to_owned();
    (a, b, draft)
}

#[tokio::test]
async fn af11_two_agents_share_one_draft_and_both_rows_count_it() {
    let s = setup(&gh_of("2.103.3"));
    let (a, b, _) = two_agents_on_one_draft(&s).await;
    assert_eq!(drafts(&s).await.len(), 1);
    assert_eq!(count(&s, &a).await, 1);
    assert_eq!(count(&s, &b).await, 1);
    let of_a = call(&s.daemon, "feedback.drafts", json!({"agent": a})).await;
    assert_eq!(of_a.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn af11_send_or_drop_clears_the_count_on_every_row() {
    let s = setup(&gh_of("2.103.3"));
    let (a, b, draft) = two_agents_on_one_draft(&s).await;
    let other = missing_agent_other(&s, &a).await;
    assert_eq!((count(&s, &a).await, count(&s, &b).await), (2, 1));
    call(&s.daemon, "feedback.draftDrop", json!({"draft": draft})).await;
    assert_eq!((count(&s, &a).await, count(&s, &b).await), (1, 0));
    call(&s.daemon, "feedback.draftRestore", json!({"draft": draft})).await;
    assert_eq!((count(&s, &a).await, count(&s, &b).await), (2, 1));
    call(&s.daemon, "feedback.draftDiscard", json!({"draft": draft})).await;
    assert_eq!((count(&s, &a).await, count(&s, &b).await), (1, 0));
    let _ = other;
}

async fn missing_agent_other(s: &Setup, agent: &str) -> Value {
    fail(s, agent_actor(agent), "agent.stop", json!({"id": "zz"})).await
}

#[tokio::test]
async fn af11_removing_an_agent_keeps_a_shared_draft() {
    let s = setup(&gh_of("2.103.3"));
    let (a, b, _) = two_agents_on_one_draft(&s).await;
    let solo = missing_agent_other(&s, &a).await;
    assert!(solo.get("error").is_some());
    call(&s.daemon, "rail.remove", json!({"id": a})).await;
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["calls"].as_array().unwrap().len(), 2);
    assert_eq!(count(&s, &b).await, 1);
}

#[tokio::test]
async fn af12_drafts_survive_a_rupd_restart() {
    let mut s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    save(&s, &id, note(&id, "a note", Some("agent.dir"))).await;
    save(&s, &id, note(&id, "second", None)).await;
    let before = drafts(&s).await;
    reopened(&mut s);
    assert_eq!(drafts(&s).await, before);
    assert_eq!(count(&s, &id).await, 2);
}

#[tokio::test]
async fn af12_a_sent_draft_is_gone_after_restart() {
    let mut s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let draft = drafts(&s).await[0]["id"].clone();
    call(&s.daemon, "feedback.draftDiscard", json!({"draft": draft})).await;
    missing_agent_other(&s, &id).await;
    let dropped = drafts(&s).await[0]["id"].clone();
    call(&s.daemon, "feedback.draftDrop", json!({"draft": dropped})).await;
    reopened(&mut s);
    assert!(drafts(&s).await.is_empty());
    let err = call_as(
        &s.daemon,
        Actor::user(),
        "feedback.draftRestore",
        json!({"draft": dropped}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn af12_a_dropped_draft_is_gone_after_restart_even_inside_the_undo_window() {
    let mut s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let draft = drafts(&s).await[0]["id"].clone();
    call(&s.daemon, "feedback.draftDrop", json!({"draft": draft})).await;
    reopened(&mut s);
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &id).await, 0);
}

#[tokio::test]
async fn af13_held_calls_show_as_a_draft_after_rupd_starts() {
    let mut s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let pending = |agent: &str, time: u64| json!({"time": time, "agent": agent, "tool": "agent_get", "error": "no Daemon", "input": "{}"});
    let handed = json!({"calls": [pending(&id, 1000), pending("ghost", 500)]});
    call_as(
        &s.daemon,
        agent_actor(&id),
        "feedback.failed",
        handed.clone(),
    )
    .await
    .unwrap();
    let app = call_as(&s.daemon, Actor::user(), "feedback.failed", handed)
        .await
        .unwrap_err();
    assert_eq!(app.code, code::INVALID_PARAMS);
    reopened(&mut s);
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["tool"], "agent_get");
    assert_eq!(
        all[0]["text"],
        "agent_get failed: no Daemon\n\nFirst call input: {}"
    );
    let times: Vec<_> = all[0]["calls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["time"].as_u64().unwrap(),
                c["agent"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(times, [(500, "ghost".to_owned()), (1000, id.clone())]);
    assert_eq!(count(&s, &id).await, 1);
}

#[tokio::test]
async fn af16_held_calls_make_one_draft_per_tool_named_for_the_tool() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let pending = |tool: &str, time: u64, input: &str| json!({"time": time, "agent": id, "tool": tool, "error": "no Daemon", "input": input});
    let handed = json!({"calls": [
        pending("agent_get", 1, "{}"),
        pending("terminal_screen", 2, "{\"id\":1}"),
        pending("agent_get", 3, "{\"x\":2}"),
    ]});
    call_as(&s.daemon, agent_actor(&id), "feedback.failed", handed)
        .await
        .unwrap();
    let all = drafts(&s).await;
    assert_eq!(all.len(), 2);
    let of = |tool: &str| all.iter().find(|d| d["tool"] == tool).unwrap();
    assert_eq!(of("agent_get")["calls"].as_array().unwrap().len(), 2);
    assert_eq!(
        of("agent_get")["text"],
        "agent_get failed: no Daemon\n\nFirst call input: {}"
    );
    assert_eq!(of("terminal_screen")["calls"].as_array().unwrap().len(), 1);
    assert_eq!(
        of("terminal_screen")["text"],
        "terminal_screen failed: no Daemon\n\nFirst call input: {\"id\":1}"
    );
}

#[tokio::test]
async fn af14_merge_makes_later_failures_of_either_key_join_it() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    missing_agent_other(&s, &id).await;
    let first = drafts(&s).await[1].clone();
    let second = drafts(&s).await[0].clone();
    let merged = call(
        &s.daemon,
        "feedback.draftMerge",
        json!({"drafts": [first["id"], second["id"]]}),
    )
    .await;
    assert_eq!(merged["calls"].as_array().unwrap().len(), 2);
    assert_eq!(
        merged["text"],
        json!(format!(
            "{}\n\n{}",
            first["text"].as_str().unwrap(),
            second["text"].as_str().unwrap()
        ))
    );
    assert_eq!(drafts(&s).await.len(), 1);
    missing_agent(&s, &id, "yy").await;
    missing_agent_other(&s, &id).await;
    let all = drafts(&s).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["calls"].as_array().unwrap().len(), 4);
    assert_eq!(count(&s, &id).await, 1);
}

#[tokio::test]
async fn af14_an_agent_is_forbidden_drop_and_merge() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    missing_agent(&s, &id, "zz").await;
    let draft = drafts(&s).await[0]["id"].clone();
    for (method, params) in [
        ("feedback.draftDrop", json!({"draft": draft})),
        ("feedback.draftRestore", json!({"draft": draft})),
        ("feedback.draftMerge", json!({"drafts": [draft, draft]})),
        ("feedback.drafts", json!({})),
        ("feedback.draftDiscard", json!({"draft": draft})),
    ] {
        let err = call_as(&s.daemon, agent_actor(&id), method, params)
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN, "{method}");
    }
    assert_eq!(drafts(&s).await.len(), 1);
}

fn gh_viewing(state: &str) -> String {
    format!(
        r#"case "$1 $2" in
"--version ") echo "gh version 2.103.3";;
"issue view") echo '{{"state":"{state}","url":"https://github.com/o/r/issues/12"}}';;
*) echo https://github.com/o/r/issues/7300;;
esac"#
    )
}

fn comments(s: &Setup) -> Vec<String> {
    argv(s)
        .into_iter()
        .filter(|line| line.starts_with("issue comment"))
        .collect()
}

fn send_to(issue: u64) -> Value {
    let mut p = send("terminal_open failed");
    p["issue"] = json!(issue);
    p
}

#[tokio::test]
async fn af4_send_with_an_issue_runs_one_issue_comment() {
    let s = setup(&gh_viewing("OPEN"));
    let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
    assert_eq!(
        filed,
        json!({"number": 12, "url": "https://github.com/o/r/issues/12"})
    );
    assert_eq!(
        comments(&s),
        ["issue comment 12 --repo saadshahd/roundup --body-file -"]
    );
    assert!(creates(&s).is_empty());
    let stdin = std::fs::read_to_string(s.bin.path().join("gh.stdin")).unwrap();
    assert_eq!(stdin, filed_body("terminal_open failed"));
}

#[tokio::test]
async fn af4_a_closed_issue_files_a_new_one() {
    let s = setup(&gh_viewing("CLOSED"));
    let filed = call(&s.daemon, "feedback.send", send_to(12)).await;
    assert_eq!(filed["number"], 7300);
    assert!(comments(&s).is_empty());
    assert_eq!(creates(&s).len(), 1);
}

#[tokio::test]
async fn af4_send_without_an_issue_runs_one_issue_create() {
    let s = setup(&gh_viewing("OPEN"));
    call(&s.daemon, "feedback.send", send("terminal_open failed")).await;
    assert_eq!(creates(&s).len(), 1);
    assert!(comments(&s).is_empty());
    assert_eq!(argv(&s).len(), 1, "no Issue is read without a number");
}

async fn send_note(s: &Setup, from: &str, to: &str) -> Value {
    fail(
        s,
        agent_actor(from),
        "message.send",
        json!({"to": to, "kind": "note", "body": "hello"}),
    )
    .await
}

#[tokio::test]
async fn af18_a_message_to_a_removed_agent_records_no_call() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = mode(&s).await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    let reply = send_note(&s, &sender, &gone).await;
    assert_eq!(reply["error"]["code"], json!(-32001), "{reply}");
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &sender).await, 0);
}

#[tokio::test]
async fn af18_a_message_to_an_agent_never_held_and_other_failures_still_record() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let reply = send_note(&s, &sender, "9999").await;
    assert_eq!(reply["error"]["code"], json!(-32001), "{reply}");
    assert_eq!(drafts(&s).await.len(), 1);
    let other = missing_agent(&s, &sender, "zz").await;
    assert!(other.get("error").is_some());
    assert_eq!(drafts(&s).await.len(), 2);
    assert_eq!(count(&s, &sender).await, 2);
}

#[test]
fn af17_a_signal_refused_while_the_run_stops_records_no_call() {
    use crate::route::policy::refused_while_stopping as skipped;
    let stopping = RpcError::conflict("really-probe is stopping");
    assert!(skipped("agent.signal", &stopping));
}

#[test]
fn af17_other_signal_refusals_and_other_methods_still_record() {
    use crate::route::policy::refused_while_stopping as skipped;
    let stopping = RpcError::conflict("really-probe is stopping");
    assert!(!skipped("agent.dir", &stopping));
    assert!(!skipped("agent.signal", &RpcError::conflict("busy")));
    assert!(!skipped("agent.signal", &RpcError::not_found("x")));
    assert!(!skipped(
        "agent.signal",
        &RpcError::new(rpc::code::INVALID_PARAMS, "x")
    ));
}

async fn pad_read(s: &Setup, agent: &str, name: &str) -> Value {
    fail(s, agent_actor(agent), "pad.read", json!({"name": name})).await
}

#[tokio::test]
async fn af20_a_read_of_a_pad_removed_with_its_workstream_records_no_call() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let ws = call(&s.daemon, "rail.createWorkstream", json!({"name": "w"})).await["id"].clone();
    call(&s.daemon, "pad.create", json!({"name": "notes"})).await;
    call(&s.daemon, "pad.move", json!({"name": "notes", "home": ws})).await;
    call(
        &s.daemon,
        "rail.removeSelection",
        json!({"ids": [ws], "operation": "af19-key"}),
    )
    .await;
    let reply = pad_read(&s, &id, "notes").await;
    assert_eq!(reply["error"]["code"], rpc::code::NOT_FOUND);
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &id).await, 0);
}

#[tokio::test]
async fn af20_a_read_of_a_pad_never_kept_still_records() {
    let s = setup(&gh_of("2.103.3"));
    let id = mode(&s).await;
    let reply = pad_read(&s, &id, "never").await;
    assert_eq!(reply["error"]["code"], rpc::code::NOT_FOUND);
    assert_eq!(drafts(&s).await.len(), 1);
}

#[test]
fn af19_a_signal_for_an_ended_run_records_no_call() {
    use crate::route::policy::refused_while_stopping as skipped;
    let ended = RpcError::not_found("Audit Pad Statuses has ended");
    assert!(skipped("agent.signal", &ended));
}

#[test]
fn af19_other_signal_refusals_and_other_methods_still_record() {
    use crate::route::policy::refused_while_stopping as skipped;
    let ended = RpcError::not_found("Audit Pad Statuses has ended");
    assert!(!skipped("agent.dir", &ended));
    assert!(!skipped("agent.signal", &RpcError::not_found("Audit Pad")));
    assert!(!skipped(
        "agent.signal",
        &RpcError::new(rpc::code::CONFLICT, "not found: x has ended")
    ));
    assert!(!skipped(
        "agent.signal",
        &RpcError::new(rpc::code::INVALID_PARAMS, "not found: x has ended")
    ));
}

#[path = "feedback_live_signal_tests.rs"]
mod live_signal;
