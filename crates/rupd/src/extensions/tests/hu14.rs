use contracts::Actor;
use contracts::ci::{CiExtension, CiKind, CiPayload, CiReport, CiTodo};
use serde_json::{Value, json};
use todos::Reports;

use super::hu13::hum;
use super::{Fx, Wire, with};
use crate::extensions::ci_rail::OnRail;
use crate::github_channel::apply;
use crate::github_send::Sender;

pub(super) struct Run {
    pub(super) fx: Fx,
    pub(super) user: Wire,
    gh: tempfile::TempDir,
    todo: u32,
    hold: String,
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

fn project_with_origin(root: &std::path::Path) {
    let origin = root.join("origin.git");
    std::fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "--bare", "-q"]);
    git(root, &["init", "-q"]);
    git(root, &["remote", "add", "origin", origin.to_str().unwrap()]);
}

pub(super) async fn started() -> Run {
    let gh = tempfile::tempdir().unwrap();
    let fake = crate::github::tests::fake_gh(gh.path(), "exit 0");
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let fx = with(|root| {
        hum(root);
        project_with_origin(root);
    })
    .await;
    fx.hum_may_start_ci().await;
    let mut user = fx.user().await;
    let hum_actor = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let todo = user.call("todo.create", json!({"title": "t"})).await["result"]["id"]
        .as_u64()
        .unwrap();
    let todo = u32::try_from(todo).unwrap();
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(50));
    for _ in 0..100 {
        let assigned = user
            .call("todo.assign", json!({"id": todo, "owner": hum_actor}))
            .await;
        if assigned["error"].is_null() {
            break;
        }
        tick.tick().await;
    }
    let hold = fx
        .daemon
        .todos
        .lease(todo)
        .unwrap()
        .unwrap()
        .hold
        .to_string();
    let sender = Sender::open(
        &fx.daemon.data_dir,
        fx.daemon.project.clone(),
        crate::github::program(),
    )
    .unwrap();
    sender
        .owe_start(&CiPayload {
            run_key: "k1".into(),
            hold: hold.clone(),
            todo: CiTodo {
                id: todo,
                title: "t".into(),
                body: String::new(),
                change: 0,
                comments: Vec::new(),
            },
            pads: Vec::new(),
            step: "build".into(),
            branch: "hum/todo".into(),
            extension: CiExtension {
                dir: String::new(),
                name: "hum".into(),
                grants: Vec::new(),
            },
            settings: json!({}),
            retries: 0,
            answer: None,
            resume_of: None,
            base: None,
        })
        .unwrap();
    sender.note_repo("k1", "acme/app").unwrap();
    storage::connect(&fx.daemon.data_dir)
        .unwrap()
        .execute("DELETE FROM ci_owed", [])
        .unwrap();
    Run {
        fx,
        user,
        gh,
        todo,
        hold,
    }
}

impl Run {
    fn report(&self, seq: u32, kind: CiKind) -> CiReport {
        CiReport {
            hold: self.hold.clone(),
            report: format!("k1/impl:{seq}"),
            run: (seq == 1).then(|| "555".to_owned()),
            kind,
        }
    }

    pub(super) async fn apply(&self, report: &CiReport) {
        let daemon = &self.fx.daemon;
        let reports = Reports::open(&daemon.data_dir).unwrap();
        let ctx = daemon.ctx(Actor::daemon());
        apply(&reports, &OnRail(daemon), &ctx, self.todo, report)
            .await
            .unwrap();
    }

    pub(super) fn status(&self, seq: u32, kind: contracts::Kind, label: &str) -> CiReport {
        self.report(
            seq,
            CiKind::Status {
                status_kind: kind,
                label: label.into(),
            },
        )
    }

    pub(super) async fn ci_nodes(&mut self) -> (Vec<Value>, Value) {
        let tree = self.user.call("rail.tree", Value::Null).await["result"]
            .as_array()
            .unwrap()
            .clone();
        let mode = tree
            .iter()
            .find(|node| node["id"] == "ext:hum")
            .unwrap()
            .clone();
        let agents = tree
            .into_iter()
            .filter(|node| node["place"].is_object())
            .collect();
        (agents, mode)
    }

    fn cancels(&self) -> Vec<String> {
        std::fs::read_to_string(self.gh.path().join("gh.argv"))
            .unwrap_or_default()
            .lines()
            .filter(|line| line.starts_with("run cancel"))
            .map(str::to_owned)
            .collect()
    }
}

#[tokio::test]
async fn hu14_the_first_report_adds_a_rail_node_with_a_github_ci_place() {
    let mut run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    run.apply(&run.status(2, contracts::Kind::Working, "testing"))
        .await;
    let (nodes, mode) = run.ci_nodes().await;
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    assert_eq!(nodes[0]["parent"], mode["id"]);
    assert_eq!(
        nodes[0]["place"],
        json!({"type": "github-ci", "repo": "acme/app", "run": "555", "branch": "hum/todo"})
    );
    assert!(nodes[0]["terminal_id"].is_null());
}

#[tokio::test]
async fn hu14_the_kind_folds_from_reported_status_kinds() {
    let mut run = started().await;
    let steps = [
        (contracts::Kind::Working, "working"),
        (contracts::Kind::NeedsYou, "needs-you"),
        (contracts::Kind::Done, "done"),
    ];
    for (n, (kind, word)) in steps.into_iter().enumerate() {
        run.apply(&run.status(u32::try_from(n).unwrap() + 1, kind, word))
            .await;
        let (nodes, _) = run.ci_nodes().await;
        assert_eq!(nodes[0]["status"]["kind"], word);
        assert_eq!(nodes[0]["status"]["label"], word);
    }
}

#[tokio::test]
async fn hu14_stop_cancels_the_run_and_makes_the_user_owner() {
    let mut run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    let (nodes, _) = run.ci_nodes().await;
    let id = nodes[0]["id"].clone();
    let stopped = run.user.call("agent.stop", json!({ "id": id })).await;
    assert!(stopped["error"].is_null(), "{stopped}");
    let todo = run.user.call("todo.get", json!({"id": run.todo})).await["result"].clone();
    assert_eq!(todo["owner"]["kind"], "user", "{todo}");
    assert_eq!(run.cancels(), ["run cancel 555"]);
}

#[tokio::test]
async fn hu17_a_ci_agents_chunks_reach_its_terminal_once_each() {
    use base64::Engine;
    let mut run = started().await;
    let chunk = |seq: u32, bytes: &[u8]| {
        run.report(
            seq,
            CiKind::Terminal {
                at: 1,
                bytes: base64::engine::general_purpose::STANDARD.encode(bytes),
            },
        )
    };
    let reports = [chunk(1, b"one "), chunk(2, b"two "), chunk(3, b"three")];
    for report in &reports {
        run.apply(report).await;
    }
    for report in &reports {
        run.apply(report).await;
    }
    let (nodes, _) = run.ci_nodes().await;
    let id = nodes[0]["terminal_id"].as_str().unwrap().to_owned();
    let read = run
        .fx
        .daemon
        .terminals
        .read(&contracts::terminal::ReadParams {
            id: id.clone(),
            after: Some(0),
            reader: None,
            max: None,
        })
        .unwrap();
    assert_eq!(read.text.trim_end(), "one two three");
    assert!(
        run.fx
            .daemon
            .terminals
            .write(&id, b"x")
            .await
            .is_err_and(|err| err.message.contains("read-only"))
    );
}

fn command(name: &str) -> contracts::agent::SessionCommand {
    contracts::agent::SessionCommand {
        name: name.into(),
        description: "d".into(),
        argument_hint: "<x>".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn hu35_the_ci_node_keeps_the_list() {
    let mut run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    let (nodes, _) = run.ci_nodes().await;
    let id = nodes[0]["id"].clone();
    let names = |read: Value| -> Vec<String> {
        read["result"]["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let before = run.user.call("agent.commands", json!({ "id": id })).await;
    assert!(names(before).is_empty());
    let list = |run: &Run, seq, rows: &[&str]| {
        run.report(
            seq,
            CiKind::Commands {
                commands: rows.iter().map(|name| command(name)).collect(),
            },
        )
    };
    run.apply(&list(&run, 2, &["deploy", "ship"])).await;
    let read = run.user.call("agent.commands", json!({ "id": id })).await;
    assert_eq!(read["result"]["commands"][0]["argumentHint"], "<x>");
    assert_eq!(names(read), ["deploy", "ship"]);
    run.apply(&list(&run, 3, &["review"])).await;
    let read = run.user.call("agent.commands", json!({ "id": id })).await;
    assert_eq!(names(read), ["review"]);
}

impl Run {
    async fn restart(self) -> Self {
        let Run {
            fx, gh, todo, hold, ..
        } = self;
        let Fx { root, socket, .. } = fx;
        std::fs::remove_file(&socket).unwrap();
        let fx = super::open(root, "node", std::time::Duration::from_secs(10), |_| ()).await;
        fx.hum_may_start_ci().await;
        let user = fx.user().await;
        Run {
            fx,
            user,
            gh,
            todo,
            hold,
        }
    }
}

#[tokio::test]
async fn hu41_a_ci_node_keeps_its_mode_and_kind_across_a_restart() {
    let run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    let mut run = run.restart().await;
    let (nodes, mode) = run.ci_nodes().await;
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    assert_eq!(nodes[0]["parent"], mode["id"]);
    assert_eq!(nodes[0]["place"]["branch"], "hum/todo");
    assert_eq!(nodes[0]["status"]["kind"], "working");
    assert_eq!(nodes[0]["status"]["label"], "building");
}

#[tokio::test]
async fn hu41_a_report_after_a_restart_folds_from_the_kept_kind() {
    let run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    let mut run = run.restart().await;
    run.apply(&run.status(2, contracts::Kind::NeedsYou, "needs-you"))
        .await;
    let (nodes, mode) = run.ci_nodes().await;
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    assert_eq!(nodes[0]["parent"], mode["id"]);
    assert_eq!(nodes[0]["status"]["kind"], "needs-you");
}

#[tokio::test]
async fn hu41_an_ended_hold_stays_off_the_rail_after_a_restart() {
    let mut run = started().await;
    run.apply(&run.status(1, contracts::Kind::Working, "building"))
        .await;
    let (nodes, _) = run.ci_nodes().await;
    let removed = run
        .user
        .call("rail.remove", json!({"id": nodes[0]["id"]}))
        .await;
    assert!(removed["error"].is_null(), "{removed}");
    let mut run = run.restart().await;
    let (nodes, _) = run.ci_nodes().await;
    assert!(nodes.is_empty(), "{nodes:?}");
}
