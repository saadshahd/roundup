use std::sync::Arc;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

struct Run {
    _dir: tempfile::TempDir,
    server: tokio::task::JoinHandle<()>,
    user: Client,
    parent: Client,
    child: Client,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn connect(socket: &std::path::Path, actor: Value) -> Client {
    let client = Client::connect(socket).await.unwrap();
    client
        .request("daemon.identify", json!({ "actor": actor }))
        .await
        .unwrap();
    client
}

async fn start() -> Run {
    start_with(json!({"facts":["no sidebar","keep 54ch","use the draft"],"draft":"d"})).await
}

async fn start_with(pin: Value) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let daemon = Arc::new(daemon);
    let served = daemon.clone();
    let server = tokio::spawn(async move {
        let _ = rupd::serve(UnixListener::bind(&socket).unwrap(), served, watchers).await;
    });
    let db = rusqlite::Connection::open(dir.path().join("project.db")).unwrap();
    db.execute(
        "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id) VALUES (1,'agent','Parent',NULL,0,1,'t1')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id,pin) VALUES (2,'agent','Child','1',0,1,'t2',?)",
        [pin.to_string()],
    )
    .unwrap();
    daemon.resync_view();
    let socket = dir.path().join("rupd.sock");
    let user = Client::connect(&socket).await.unwrap();
    let parent = connect(&socket, json!({"kind": "agent", "id": "1", "parent": null})).await;
    let child = connect(&socket, json!({"kind": "agent", "id": "2", "parent": "1"})).await;
    Run {
        _dir: dir,
        server,
        user,
        parent,
        child,
    }
}

impl Run {
    async fn check(&self, verdicts: Value) {
        self.parent
            .request(
                "agent.checkReport",
                json!({"agent": "2", "verdicts": verdicts}),
            )
            .await
            .unwrap();
    }

    async fn inbox(&self, client: &Client) -> Vec<String> {
        let list = client.request("message.list", json!({})).await.unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .filter(|m| m["kind"] == "note" && m["to"] == "2")
            .map(|m| m["body"].as_str().unwrap().to_owned())
            .collect()
    }

    fn stored_checks(&self) -> Value {
        let db = rusqlite::Connection::open(self._dir.path().join("project.db")).unwrap();
        let stored: Option<String> = db
            .query_row("SELECT pin_checks FROM nodes WHERE id = 2", [], |row| {
                row.get(0)
            })
            .unwrap();
        stored.map_or(Value::Null, |json| serde_json::from_str(&json).unwrap())
    }

    async fn tree(&self) -> Value {
        self.user.request("rail.tree", json!({})).await.unwrap()
    }
}

fn without_checks(mut tree: Value) -> Value {
    for node in tree.as_array_mut().unwrap() {
        let node = node.as_object_mut().unwrap();
        node.remove("inbox");
    }
    tree
}

fn without_feedback_drafts(mut tree: Value) -> Value {
    for node in tree.as_array_mut().unwrap() {
        node.as_object_mut().unwrap().remove("feedback_drafts");
    }
    tree
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646a_the_daemon_keeps_pin_checks_on_the_child_row() {
    let run = start().await;
    assert_eq!(run.stored_checks(), Value::Null);
    run.check(json!([
        {"fact": 2, "kind": "drifted", "note": "the step column is 60ch"},
        {"fact": 1, "kind": "held"},
    ]))
    .await;
    run.check(json!([{"fact": 2, "kind": "held"}])).await;
    assert_eq!(
        run.stored_checks(),
        json!([{"fact": 1, "kind": "held"}, {"fact": 2, "kind": "held", "note": "the step column is 60ch", "fixed": true}])
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_a_drifted_verdict_sends_the_note_byte_for_byte() {
    let run = start().await;
    run.check(json!([{"fact": 2, "kind": "drifted", "note": "line one\nline two"}]))
        .await;
    assert_eq!(
        run.inbox(&run.child).await,
        [
            "Your report breaks pin fact 2: “keep 54ch”\nline one\nline two\nFix that, then report again."
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_two_drifts_send_two_notes_in_order() {
    let run = start().await;
    run.check(json!([
        {"fact": 3, "kind": "drifted", "note": "third"},
        {"fact": 1, "kind": "drifted", "note": "first"},
    ]))
    .await;
    let notes = run.inbox(&run.child).await;
    assert_eq!(notes.len(), 2);
    assert!(notes[0].starts_with("Your report breaks pin fact 1: “no sidebar”\nfirst\n"));
    assert!(notes[1].starts_with("Your report breaks pin fact 3: “use the draft”\nthird\n"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_held_and_clashed_send_no_note() {
    let run = start().await;
    run.check(json!([
        {"fact": 1, "kind": "held"},
        {"fact": 2, "kind": "clashed", "note": "the test needs 60ch"},
    ]))
    .await;
    assert!(run.inbox(&run.child).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_a_drift_raises_no_attention_and_changes_no_status() {
    let run = start().await;
    let before = run.tree().await;
    run.check(json!([{"fact": 1, "kind": "drifted", "note": "built it"}]))
        .await;
    run.check(json!([{"fact": 1, "kind": "held"}])).await;
    assert_eq!(without_checks(run.tree().await), without_checks(before));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a9141b_rail_tree_nodes_carry_no_pin_fields() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let (daemon, watchers) = rupd::Daemon::open(dir.path()).unwrap();
    let daemon = Arc::new(daemon);
    let served = daemon.clone();
    let bound = UnixListener::bind(&socket).unwrap();
    let server = tokio::spawn(async move {
        let _ = rupd::serve(bound, served, watchers).await;
    });
    let db = rusqlite::Connection::open(dir.path().join("project.db")).unwrap();
    db.execute(
        "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id) VALUES (1,'agent','Plain',NULL,0,1,'t1')",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO nodes(id,kind,name,parent,ord,attempt,terminal_id,pin) VALUES (2,'agent','Pinned',NULL,1,1,'t2',?)",
        [r#"{"facts":["b","a"],"draft":"d"}"#],
    )
    .unwrap();
    daemon.resync_view();
    let user = Client::connect(&socket).await.unwrap();
    let tree = user.request("rail.tree", json!({})).await.unwrap();
    let node = |id: &str| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .unwrap()
            .clone()
    };
    for id in ["1", "2"] {
        assert!(node(id).get("pin").is_none());
        assert!(node(id).get("pin_checks").is_none());
    }
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646d_a_repeated_fact_sends_no_note() {
    let run = start().await;
    let err = run
        .parent
        .request(
            "agent.checkReport",
            json!({"agent": "2", "verdicts": [
                {"fact": 2, "kind": "drifted", "note": "x"},
                {"fact": 2, "kind": "held"},
            ]}),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("more than once"), "{err}");
    assert!(run.inbox(&run.user).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_a_long_fact_is_cut_to_fit_the_body_cap() {
    let note = format!("{}\n{}", "n".repeat(1000), "m".repeat(1000));
    for fact in ["a".repeat(8000), "é".repeat(8000)] {
        let run = start_with(json!({"facts": [fact], "draft": "d"})).await;
        run.check(json!([{"fact": 1, "kind": "drifted", "note": note}]))
            .await;
        let notes = run.inbox(&run.child).await;
        assert_eq!(notes.len(), 1);
        let body = &notes[0];
        assert!(body.len() <= 8192);
        assert!(body.ends_with(&format!("”\n{note}\nFix that, then report again.")));
        let quote = body
            .strip_prefix("Your report breaks pin fact 1: “")
            .and_then(|rest| rest.split_once("…”"))
            .unwrap()
            .0;
        assert!(fact.starts_with(quote));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8646b_a_note_over_2048_bytes_fails_and_records_nothing() {
    let run = start().await;
    let before = run.tree().await;
    let error = run
        .parent
        .request(
            "agent.checkReport",
            json!({"agent": "2", "verdicts": [{"fact": 1, "kind": "drifted", "note": "x".repeat(2049)}]}),
        )
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("INVALID_PARAMS") || format!("{error}").contains("2048"));
    assert_eq!(
        without_feedback_drafts(run.tree().await),
        without_feedback_drafts(before)
    );
    assert!(run.inbox(&run.child).await.is_empty());
}
