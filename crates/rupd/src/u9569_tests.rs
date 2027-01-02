#![allow(clippy::disallowed_methods)]
use super::*;
use crate::auto_tests::call;
use crate::tests::{ask, daemon_in};
use contracts::message::{ProgressParams, ReportParams};

fn fixture(dir: &Path) -> Daemon {
    let db = storage::connect(dir).unwrap();
    db.execute(
        "INSERT OR IGNORE INTO nodes(id,kind,name,parent,ord) VALUES(1,'agent','Direct',NULL,0)",
        [],
    )
    .unwrap();
    let daemon = daemon_in(dir);
    daemon.agents.start_for_test("1", None).unwrap();
    daemon
}

fn conn() -> Conn {
    let (events, _) = mpsc::unbounded_channel();
    Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: None,
        peer_key: None,
        events,
        output: None,
    }
}

fn report_of(project: &str, output: &str) -> ReportParams {
    serde_json::from_value(json!({
        "project": project, "id": "1", "key": "k", "delivery": "d",
        "target": {"id": "t", "revision": "1"},
        "output": {"project": project, "id": output},
        "result": "done", "next": "", "state": "reported",
        "check": {"kind": "unsupported", "source": "none"},
    }))
    .unwrap()
}

async fn refusal(daemon: &Daemon, method: &str, params: Value) -> String {
    let line = json!({"id":1,"method":method,"params":params}).to_string();
    ask(daemon, &line).await["error"]["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[tokio::test]
async fn u9569b_a_project_key_names_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let read = |project: String| {
        let daemon = &daemon;
        async move {
            daemon
                .result_instructions(
                    &conn(),
                    &ProgressParams {
                        project,
                        id: "1".into(),
                        order: None,
                    },
                )
                .await
        }
    };
    let by_key = read(daemon.project_key.clone()).await.unwrap();
    let by_path = read(daemon.project.to_string_lossy().into_owned())
        .await
        .unwrap();
    assert_eq!(by_key.revisions.len(), by_path.revisions.len());
    let other = read("another-project".into()).await.unwrap_err();
    assert!(
        other.message.contains("another Project"),
        "{}",
        other.message
    );
}

async fn instructions_error(daemon: &Daemon, id: &str) -> String {
    let params = ProgressParams {
        project: daemon.project_key.clone(),
        id: id.into(),
        order: None,
    };
    daemon
        .result_instructions(&conn(), &params)
        .await
        .unwrap_err()
        .message
}

async fn send_three(daemon: &Daemon) -> String {
    let mut last = Value::Null;
    for _ in 0..3 {
        last = call(
            daemon,
            "message.send",
            json!({"to":"1","kind":"note","body":"hi"}),
        )
        .await;
    }
    last["id"].to_string()
}

fn remove_agent_holding(dir: &Path, id: &str) {
    storage::connect(dir)
        .unwrap()
        .execute(
            "INSERT INTO instruction_revisions(agent, work) VALUES (?1, ?2)",
            [
                id,
                &json!({"kind":"work","title":"T","ask":"a","done":"d"}).to_string(),
            ],
        )
        .unwrap();
}

#[tokio::test]
async fn u9569c_a_message_id_in_the_agent_field_names_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut last = Value::Null;
    for _ in 0..3 {
        last = call(
            &daemon,
            "message.send",
            json!({"to":"1","kind":"note","body":"hi"}),
        )
        .await;
    }
    let id = last["id"].to_string();
    let said = refusal(&daemon, "message.report", json!({"id":id})).await;
    assert!(said.contains("is a Message"), "{said}");
    assert!(said.contains("takes an Agent"), "{said}");
    assert!(said.contains("`Direct`"), "{said}");
}

#[tokio::test]
async fn u12766_a_removed_agents_id_that_is_also_a_message_id_says_both() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let id = send_three(&daemon).await;
    remove_agent_holding(dir.path(), &id);
    let said = refusal(&daemon, "message.progress", json!({"id":id})).await;
    assert!(
        said.contains(&format!("Agent `{id}` is no longer on the Rail")),
        "{said}"
    );
    assert!(said.contains("is also a Message"), "{said}");
    assert!(said.contains("`Direct`"), "{said}");
    let unknown = refusal(&daemon, "message.progress", json!({"id":"99999"})).await;
    assert!(!unknown.contains("no longer on the Rail"), "{unknown}");
}

#[tokio::test]
async fn u12769_every_message_method_with_an_id_gives_the_same_message_answer() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let id = send_three(&daemon).await;
    let messages = |dir: &Path| -> i64 {
        storage::connect(dir)
            .unwrap()
            .query_row("SELECT count(*) FROM messages", [], |row| row.get(0))
            .unwrap()
    };
    let before = messages(dir.path());
    let report = refusal(&daemon, "message.report", json!({"id":id})).await;
    let progress = refusal(&daemon, "message.progress", json!({"id":id})).await;
    let read = instructions_error(&daemon, &id).await;
    assert!(report.contains("is a Message"), "{report}");
    assert_eq!(report, progress);
    assert_eq!(report, read);
    remove_agent_holding(dir.path(), &id);
    let report = refusal(&daemon, "message.report", json!({"id":id})).await;
    let progress = refusal(&daemon, "message.progress", json!({"id":id})).await;
    let read = instructions_error(&daemon, &id).await;
    assert!(report.contains("no longer on the Rail"), "{report}");
    assert_eq!(report, progress);
    assert_eq!(report, read);
    assert_eq!(messages(dir.path()), before);
}

#[tokio::test]
async fn u9569d_a_pad_as_output_names_deliverable_publish() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut request_params = report_of(&daemon.project_key, "Plan");
    let said = daemon
        .reported_output(&conn(), &mut request_params)
        .await
        .unwrap_err();
    assert!(
        said.message
            .contains("a Pad is not one: publish its revision, then report that id"),
        "{}",
        said.message
    );
    assert!(!said.message.contains("another Project"));
    let mut foreign = report_of("some-other-project", "Plan");
    let said = daemon
        .reported_output(&conn(), &mut foreign)
        .await
        .unwrap_err();
    assert!(said.message.contains("another Project"), "{}", said.message);
}

#[tokio::test]
async fn u9569d_a_published_pad_revision_is_reportable() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut conn = conn();
    let pad = daemon
        .route(
            &mut conn,
            "pad.create",
            json!({"name":"plan","text":"steps"}),
        )
        .await
        .unwrap();
    let record = daemon
        .route(
            &mut conn,
            "deliverable.publish",
            json!({"key":"plan","title":"Plan","target":{"kind":"pad","name":"plan","incarnation":pad["incarnation"],"revision":1}}),
        )
        .await
        .unwrap();
    for project in [
        daemon.project_key.clone(),
        daemon.project.to_string_lossy().into_owned(),
    ] {
        let mut request_params = report_of(&project, record["id"].as_str().unwrap());
        let found = daemon
            .reported_output(&conn, &mut request_params)
            .await
            .unwrap();
        assert_eq!(found.unwrap().id, record["id"]);
    }
}

#[tokio::test]
async fn u9569e_an_output_without_a_project_is_this_projects() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut conn = conn();
    let pad = daemon
        .route(
            &mut conn,
            "pad.create",
            json!({"name":"plan","text":"steps"}),
        )
        .await
        .unwrap();
    let record = daemon
        .route(
            &mut conn,
            "deliverable.publish",
            json!({"key":"plan","title":"Plan","target":{"kind":"pad","name":"plan","incarnation":pad["incarnation"],"revision":1}}),
        )
        .await
        .unwrap();
    for project in ["", "unset"] {
        let mut params = report_of(&daemon.project_key, record["id"].as_str().unwrap());
        params.output.as_mut().unwrap().project = if project.is_empty() {
            String::new()
        } else {
            "another-project".into()
        };
        let result = daemon.reported_output(&conn, &mut params).await;
        if project.is_empty() {
            assert_eq!(result.unwrap().unwrap().id, record["id"]);
        } else {
            let error = result.unwrap_err();
            assert!(
                error.message.contains("another Project"),
                "{}",
                error.message
            );
        }
    }
}

#[tokio::test]
async fn scl9784b_a_report_without_an_output_is_the_attempts_report() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut params = report_of(&daemon.project_key, "Plan");
    params.output = None;
    assert!(
        daemon
            .reported_output(&conn(), &mut params)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn scl9784b_a_report_naming_a_pad_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    let mut params = report_of(&daemon.project_key, "Plan");
    let said = daemon
        .reported_output(&conn(), &mut params)
        .await
        .unwrap_err();
    assert_eq!(said.code, rpc::code::INVALID_PARAMS);
}

#[tokio::test]
async fn rs9995a_a_report_is_accepted_while_the_door_has_32_pending() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    for n in 0..32 {
        call(
            &daemon,
            "message.send",
            json!({"to":"1","kind":"note","body":format!("pending {n}")}),
        )
        .await;
    }
    let full = refusal(
        &daemon,
        "message.send",
        json!({"to":"1","kind":"note","body":"33"}),
    )
    .await;
    assert!(full.contains("32 of 32 pending Messages"), "{full}");
    let params = serde_json::to_value(report_of(&daemon.project_key, "Plan")).unwrap();
    let said = refusal(&daemon, "message.report", params).await;
    assert!(!said.contains("pending Messages"), "{said}");
}

#[tokio::test]
async fn pd11239c_default_project_maps_only_own_worktree_folders() {
    let dir = tempfile::tempdir().unwrap();
    let db = storage::connect(dir.path()).unwrap();
    db.execute(
        "INSERT INTO nodes(id,kind,name,parent,ord,worktree_path,worktree_branch,worktree_base) VALUES(1,'agent','Direct',NULL,0,'/wt/one','b','main')",
        [],
    )
    .unwrap();
    let daemon = daemon_in(dir.path());
    let normalized = |project: Value| {
        let mut params = json!({"id": "1", "project": project});
        daemon.default_project("message.progress", &mut params);
        params["project"].clone()
    };
    assert_eq!(normalized(json!("/wt/one")), json!(daemon.project_key));
    assert_eq!(normalized(json!("/wt/two")), json!("/wt/two"));
    assert_eq!(normalized(json!("meta-harness")), json!("meta-harness"));
    let mut unrelated = json!({"project": "/wt/one"});
    daemon.default_project("message.send", &mut unrelated);
    assert_eq!(unrelated["project"], "/wt/one");
}

#[tokio::test]
async fn pd11239a_default_project_fills_the_callers_key() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    for method in ["message.progress", "message.reconcileWork"] {
        let mut params = json!({"id": "1"});
        daemon.default_project(method, &mut params);
        assert_eq!(params["project"], json!(daemon.project_key), "{method}");
    }
    let reply = call(&daemon, "message.progress", json!({"id": "1"})).await;
    assert!(reply["instructions"].is_object(), "{reply}");
}

#[tokio::test]
async fn u12992_a_report_key_in_the_agent_field_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    for method in ["message.progress", "message.report"] {
        for key in ["report-8529", "report-8529-2"] {
            let said = refusal(&daemon, method, json!({"id":key})).await;
            assert!(
                said.contains(&format!("`{key}` is a report key, not an Agent")),
                "{said}"
            );
            assert!(
                said.contains("`id` takes an Agent name, id or `me`"),
                "{said}"
            );
            assert!(
                !said.contains("not found") && !said.contains("Rail names"),
                "{said}"
            );
        }
    }
    let other = refusal(&daemon, "message.progress", json!({"id":"report-x"})).await;
    assert!(other.contains("available Agent Rail names"), "{other}");
}

#[tokio::test]
async fn u13436_a_removed_agents_id_says_it_has_left_the_rail() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = fixture(dir.path());
    remove_agent_holding(dir.path(), "21");
    for method in ["message.progress", "message.report"] {
        let reply = ask(
            &daemon,
            &json!({"id":1,"method":method,"params":{"id":"21"}}).to_string(),
        )
        .await;
        let said = reply["error"]["message"].as_str().unwrap_or_default();
        assert_eq!(reply["error"]["code"], rpc::code::NOT_FOUND, "{reply}");
        assert!(
            said.contains(
                "Agent `21` is no longer on the Rail; `id` takes an Agent name, id or `me`"
            ),
            "{said}"
        );
        assert!(said.contains("available Agent Rail names"), "{said}");
        let never = refusal(&daemon, method, json!({"id":"22"})).await;
        assert!(never.starts_with("not found: Agent \"22\""), "{never}");
        assert!(!never.contains("no longer on the Rail"), "{never}");
    }
}
