#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const BOUND: Duration = Duration::from_secs(10);

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

struct Run {
    user: Client,
    door_client: Client,
    door: String,
    key: String,
    dir: tempfile::TempDir,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
    daemon: Arc<rupd::Daemon>,
}

impl Run {
    async fn start() -> Self {
        Self::start_with(None).await
    }

    async fn start_with(fault: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        std::fs::write(project.join("seed"), "seed").unwrap();
        git(project, &["init", "-q", "-b", "main"]);
        git(project, &["add", "-A"]);
        git(project, &["commit", "-q", "-m", "seed"]);
        let fake = project.join("fake-claude");
        std::fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nwhile read line; do :; done\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rup = project.join("rup");
        std::fs::write(&rup, "").unwrap();
        let launcher = agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            project.join("claude.json"),
            rup,
            None,
        );
        let data = project.join("data");
        let (daemon, watchers) = match fault {
            Some(op) => {
                rupd::test_support::daemon_with_messages_fault(project, &data, launcher, || 1, op)
            }
            None => rupd::test_support::daemon_with_clock(project, &data, launcher, || 1),
        };
        let daemon = Arc::new(daemon);
        let socket = project.join("rupd.sock");
        let server = tokio::spawn(rupd::serve(
            UnixListener::bind(&socket).unwrap(),
            Arc::clone(&daemon),
            watchers,
        ));
        let user = Client::connect(&socket).await.unwrap();
        user.request("project.setWorktrees", json!({"on": true, "check": null}))
            .await
            .unwrap();
        let key = user.request("daemon.ping", Value::Null).await.unwrap()["projectKey"]
            .as_str()
            .unwrap()
            .to_owned();
        let door = user
            .request("rail.createWorkstream", json!({"name": "Ship"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        user.request("rail.startDoor", json!({"id": door}))
            .await
            .unwrap();
        let door_client = Client::connect(&socket).await.unwrap();
        door_client
            .request(
                "daemon.identify",
                json!({"actor": {"kind": "agent", "id": door, "parent": null}}),
            )
            .await
            .unwrap();
        let run = Self {
            user,
            door_client,
            door: door.clone(),
            key,
            dir,
            server,
            daemon,
        };
        run.turn(&door).await;
        run
    }

    async fn call(&self, method: &str, params: Value) -> Value {
        self.user
            .request(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    async fn node(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    async fn signal(&self, id: &str, payload: Value) {
        let attempt = self.node(id).await["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await;
    }

    async fn turn(&self, id: &str) {
        for event in ["UserPromptSubmit", "Stop"] {
            self.signal(id, json!({"hook_event_name": event, "prompt": "go"}))
                .await;
        }
    }

    async fn agent(&self, name: &str) -> String {
        let node = self
            .call(
                "agent.spawn",
                json!({"name": name, "parent": self.door, "cwd": self.dir.path()}),
            )
            .await;
        let id = node["id"].as_str().unwrap().to_owned();
        self.turn(&id).await;
        id
    }

    async fn asks(&self, id: &str) {
        self.signal(
            id,
            json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
                   "tool_input": {"command": "ls"}}),
        )
        .await;
    }

    async fn todo(&self, title: &str, done: bool) -> u32 {
        let todo = self.call("todo.create", json!({"title": title})).await;
        let id = todo["id"].as_u64().unwrap() as u32;
        self.call("todo.move", json!({"id": id, "home": self.door}))
            .await;
        if done {
            self.call("todo.complete", json!({"id": id})).await;
        }
        id
    }

    async fn pad(&self, name: &str) -> Value {
        self.call("pad.create", json!({"name": name, "text": "notes"}))
            .await;
        self.call("pad.move", json!({"name": name, "home": self.door}))
            .await;
        self.call("pad.read", json!({"name": name})).await
    }

    async fn notes(&self, tag: &str) -> usize {
        self.call("message.list", json!({"to": self.door}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with(tag))
            .count()
    }

    async fn settle(&self) {
        self.call("todo.create", json!({"title": "pass"})).await;
        tokio::time::timeout(BOUND, async {
            while self.notes("[settled]").await == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("no [settled] note");
    }

    async fn clear(&self, agents: &[&str], todos: &[u32]) -> Value {
        self.door_client
            .request(
                "workstream.clear_finished",
                json!({"id": self.door, "agents": agents, "todos": todos}),
            )
            .await
            .unwrap()
    }

    async fn rail_ids(&self) -> Vec<String> {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn todo_ids(&self) -> Vec<u32> {
        let todos = self.call("todo.list", Value::Null).await;
        todos
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_u64().unwrap() as u32)
            .collect()
    }

    async fn removal_project(&self) -> String {
        let shelf = self
            .call("rail.createWorkstream", json!({"name": "Probe"}))
            .await;
        let rail = self
            .call(
                "rail.remove",
                json!({"id": shelf["id"], "operation": "probe-rail"}),
            )
            .await;
        rail["deletion"]["project"].as_str().unwrap().to_owned()
    }

    async fn settled_notes(&self) -> usize {
        let mut seen = self.notes("[settled]").await;
        let mut quiet = 0;
        rupd::test_support::within("[settled] notes to stop arriving", BOUND, async {
            while quiet < 200 {
                tokio::task::yield_now().await;
                let now = self.notes("[settled]").await;
                quiet = if now == seen { quiet + 1 } else { 0 };
                seen = now;
            }
        })
        .await;
        seen
    }

    async fn finish(self) {
        self.server.abort();
        self.daemon.stop_terminals().await.unwrap();
    }
}

fn reasons(result: &Value) -> Vec<(String, String)> {
    result["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap().to_owned(),
                i["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

struct Scene {
    landed: Vec<String>,
    unlanded: String,
    asking: String,
    done: Vec<u32>,
    open: u32,
    result: Value,
    told: usize,
}

async fn scene(run: &Run) -> Scene {
    let landed = vec![
        run.agent("one").await,
        run.agent("two").await,
        run.agent("three").await,
    ];
    let unlanded = run.agent("unlanded").await;
    let tree = run.node(&unlanded).await;
    let path = tree["worktree"]["path"].as_str().expect("a Worktree");
    std::fs::write(Path::new(path).join("work.txt"), "not landed").unwrap();
    let asking = run.agent("asking").await;
    let mut done = Vec::new();
    for i in 0..4 {
        done.push(run.todo(&format!("done {i}"), true).await);
    }
    let open = run.todo("open", false).await;
    run.settle().await;
    run.asks(&asking).await;
    let told = run.settled_notes().await;
    let mut agents: Vec<&str> = landed.iter().map(String::as_str).collect();
    agents.extend([unlanded.as_str(), asking.as_str()]);
    let todos: Vec<u32> = done.iter().copied().chain([open]).collect();
    let result = run.clear(&agents, &todos).await;
    Scene {
        landed,
        unlanded,
        asking,
        done,
        open,
        told,
        result,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8673d_one_settlement_turn_clears_the_finished_items_and_keeps_the_rest() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let told = s.told;

    let rail = run.rail_ids().await;
    for id in &s.landed {
        assert!(!rail.contains(id), "{id} is cleared");
    }
    assert!(rail.contains(&s.unlanded) && rail.contains(&s.asking));
    let todos = run.todo_ids().await;
    assert!(s.done.iter().all(|id| !todos.contains(id)));
    assert!(todos.contains(&s.open));
    assert_eq!(
        reasons(&s.result),
        [
            ("unlanded".to_owned(), "unlanded".to_owned()),
            ("asking".to_owned(), "asking".to_owned()),
            ("open".to_owned(), "open_todo".to_owned()),
        ]
    );
    let summary = s.result["summary"].as_str().unwrap();
    assert!(
        summary.starts_with("Cleared 3 Agents, 4 Todos. Restore: roundup://"),
        "{summary}"
    );

    run.call("todo.create", json!({"title": "pass"})).await;
    assert_eq!(run.settled_notes().await, told);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8673d_restore_brings_every_cleared_item_back() {
    let run = Run::start().await;
    let rail_project = run.removal_project().await;
    let s = scene(&run).await;
    let operation = s.result["operation"].as_str().unwrap();

    run.call(
        "rail.restore",
        json!({"project": rail_project, "operation": format!("{operation}-agents")}),
    )
    .await;
    run.call(
        "todo.restore",
        json!({"operation": format!("{operation}-todos")}),
    )
    .await;

    let rail = run.rail_ids().await;
    assert!(s.landed.iter().all(|id| rail.contains(id)));
    let todos = run.todo_ids().await;
    assert!(s.done.iter().all(|id| todos.contains(id)));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8673a_each_refusal_names_its_reason() {
    let run = Run::start().await;

    let blocker = run.todo("blocker", true).await;
    let open = run.todo("open", false).await;
    run.call(
        "todo.setBlockers",
        json!({"id": open, "blockers": [blocker]}),
    )
    .await;
    let prompt = run.agent("prompt").await;
    run.asks(&prompt).await;
    let job = run
        .door_client
        .request(
            "agent.spawn",
            json!({"name": "job", "cwd": run.dir.path(), "role": "job", "prompt": "Do it.",
                   "order": {"kind": "work", "ask": "Do it", "done": "Done", "limits": []}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.turn(&job).await;
    let other = run
        .call("rail.createWorkstream", json!({"name": "Other"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let stranger = run
        .call(
            "agent.spawn",
            json!({"name": "stranger", "parent": other, "cwd": run.dir.path()}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.turn(&stranger).await;

    let result = run.clear(&[&prompt, &job, &stranger], &[blocker]).await;
    assert_eq!(
        reasons(&result),
        [
            ("prompt".to_owned(), "asking".to_owned()),
            ("job".to_owned(), "not_finished".to_owned()),
            ("stranger".to_owned(), "not_in_workstream".to_owned()),
            ("blocker".to_owned(), "blocker_of_open_todo".to_owned()),
        ]
    );
    assert!(result["cleared"].as_array().unwrap().is_empty());
    assert_eq!(result["summary"], "Cleared nothing.");
    run.finish().await;
}

fn restore_link(run: &Run, operation: &str) -> String {
    contracts::link::object_link("restore", operation, &run.key)
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8683_link_read_of_a_restore_link_lists_the_cleared_items() {
    let run = Run::start().await;
    let s = scene(&run).await;
    let operation = s.result["operation"].as_str().unwrap();
    let summary = s.result["summary"].as_str().unwrap();
    let link = restore_link(&run, operation);
    assert!(summary.ends_with(&link), "{summary}");

    let read = run.call("link.read", json!({"url": link})).await;
    assert_eq!(read["kind"], "restore");
    let kinds = |kind: &str, restorable: bool| {
        read["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == kind && i["restorable"] == restorable)
            .count()
    };
    assert_eq!((kinds("agent", true), kinds("todo", true)), (3, 4));

    run.call(
        "todo.restore",
        json!({"operation": format!("{operation}-todos")}),
    )
    .await;
    let read = run.call("link.read", json!({"url": link})).await;
    let todos = |restorable: bool| {
        read["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "todo" && i["restorable"] == restorable)
            .count()
    };
    assert_eq!((todos(true), todos(false)), (0, 4));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8683_an_unknown_restore_key_is_not_found() {
    let run = Run::start().await;
    let err = run
        .user
        .request(
            "link.read",
            json!({"url": restore_link(&run, "clear-nowhere-1")}),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("not found"), "{err}");
    run.finish().await;
}

impl Run {
    async fn pad_as_door(&self, name: &str) {
        self.door_client
            .request("pad.create", json!({"name": name, "text": "notes"}))
            .await
            .unwrap();
        self.call("pad.move", json!({"name": name, "home": self.door}))
            .await;
    }

    async fn pad_names(&self) -> Vec<String> {
        let pads = self.call("pad.list", Value::Null).await;
        pads.as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn settled_body(&self, at: usize) -> String {
        let notes = self.call("message.list", json!({"to": self.door})).await;
        notes
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with("[settled]"))
            .nth(at)
            .expect("a [settled] note")["body"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_a_settled_note_with_no_open_need_removes_every_unkept_pad_including_a_made_one() {
    let run = Run::start().await;
    run.pad_as_door("made").await;
    run.pad("plain").await;
    run.agent("one").await;
    run.settle().await;
    assert!(run.pad_names().await.is_empty());
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_a_kept_pad_stays() {
    let run = Run::start().await;
    run.pad("record").await;
    run.pad("scratch").await;
    run.call("pad.keep", json!({"name": "record", "kept": true}))
        .await;
    run.agent("one").await;
    run.settle().await;
    assert_eq!(run.pad_names().await, ["record"]);
    let cleared = run.call("pad.cleared", Value::Null).await;
    assert_eq!(cleared[0]["kept"], 1);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_one_open_need_keeps_every_pad_of_the_workstream() {
    let run = Run::start().await;
    run.pad("asking").await;
    run.pad("other").await;
    run.call(
        "pad.need",
        json!({"name": "asking", "kind": "read", "why": "read me"}),
    )
    .await;
    run.agent("one").await;
    run.settle().await;
    run.settled_notes().await;
    let mut names = run.pad_names().await;
    names.sort();
    assert_eq!(names, ["asking", "other"]);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_the_clear_is_one_operation_with_cause_settled() {
    let run = Run::start().await;
    run.pad("a").await;
    run.pad("b").await;
    run.agent("one").await;
    run.settle().await;
    let cleared = run.call("pad.cleared", Value::Null).await;
    let clear = &cleared[0];
    assert_eq!(clear["workstream"], run.door);
    let pads = clear["pads"].as_array().unwrap();
    assert_eq!(pads.len(), 2);
    let db = rusqlite::Connection::open(run.dir.path().join("data/project.db")).unwrap();
    let causes: Vec<String> = db
        .prepare("SELECT deletion FROM pad_sources WHERE deletion IS NOT NULL")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(causes, ["settled", "settled"]);
    let at = clear["at"].as_i64().unwrap();
    assert!(
        pads.iter()
            .all(|p| p["operation"].as_str().unwrap().contains(&at.to_string()))
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_pad_restore_of_the_clear_brings_every_pad_back() {
    let run = Run::start().await;
    run.pad("a").await;
    run.pad("b").await;
    run.agent("one").await;
    run.settle().await;
    let cleared = run.call("pad.cleared", Value::Null).await;
    let clear = &cleared[0];
    for pad in clear["pads"].as_array().unwrap() {
        run.call(
            "pad.restore",
            json!({"project": clear["project"], "operation": pad["operation"]}),
        )
        .await;
    }
    let mut names = run.pad_names().await;
    names.sort();
    assert_eq!(names, ["a", "b"]);
    let cleared = run.call("pad.cleared", Value::Null).await;
    assert!(
        cleared[0]["pads"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["restored"] == true)
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa10_the_note_names_the_cleared_pads_and_the_next_note_has_no_line_when_none_left() {
    let run = Run::start().await;
    run.pad("alpha").await;
    run.pad("beta").await;
    run.agent("one").await;
    run.settle().await;
    let first = run.settled_body(0).await;
    assert!(first.contains("Cleared 2 Pads in project "), "{first}");
    assert!(first.contains("alpha") && first.contains("beta"), "{first}");
    assert!(
        first.contains(
            "Keep what the next round needs with pad_keep, or bring one back with pad_restore."
        ),
        "{first}"
    );

    run.settled_notes().await;
    run.agent("two").await;
    run.call("todo.create", json!({"title": "pass"})).await;
    tokio::time::timeout(BOUND, async {
        while run.notes("[settled]").await < 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("no second [settled] note");
    assert!(!run.settled_body(1).await.contains("Cleared"));
    run.finish().await;
}

fn restore_key(body: &str, name: &str) -> String {
    let after = body.split(&format!("{name} (")).nth(1).unwrap();
    after.split(')').next().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn pa16_the_settled_note_names_each_cleared_pad_with_its_restore_key() {
    let run = Run::start().await;
    run.pad("alpha").await;
    run.pad("beta").await;
    run.agent("one").await;
    run.settle().await;
    let body = run.settled_body(0).await;
    let cleared = run.call("pad.cleared", Value::Null).await;
    for pad in cleared[0]["pads"].as_array().unwrap() {
        let name = pad["name"].as_str().unwrap();
        assert_eq!(
            restore_key(&body, name),
            pad["operation"].as_str().unwrap(),
            "{body}"
        );
    }
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa16_the_workstream_door_restores_a_pad_of_its_settle_clear() {
    let run = Run::start().await;
    run.pad("alpha").await;
    run.agent("one").await;
    run.settle().await;
    let body = run.settled_body(0).await;
    let project = run.call("pad.cleared", Value::Null).await[0]["project"].clone();
    run.door_client
        .request(
            "pad.restore",
            json!({"project": project, "operation": restore_key(&body, "alpha")}),
        )
        .await
        .unwrap();
    assert_eq!(run.pad_names().await, ["alpha"]);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa16_another_workstreams_door_is_refused_the_restore() {
    let run = Run::start().await;
    run.pad("alpha").await;
    run.agent("one").await;
    run.settle().await;
    let body = run.settled_body(0).await;
    let project = run.call("pad.cleared", Value::Null).await[0]["project"].clone();
    let other = run
        .call("rail.createWorkstream", json!({"name": "Other"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call("rail.startDoor", json!({"id": other})).await;
    let other_client = Client::connect(&run.dir.path().join("rupd.sock"))
        .await
        .unwrap();
    other_client
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": other, "parent": null}}),
        )
        .await
        .unwrap();
    let refused = other_client
        .request(
            "pad.restore",
            json!({"project": project, "operation": restore_key(&body, "alpha")}),
        )
        .await;
    assert!(refused.is_err());
    assert!(run.pad_names().await.is_empty());
    run.finish().await;
}

async fn stopped_child(run: &Run, name: &str) -> (String, String) {
    let id = run.agent(name).await;
    let path = run.node(&id).await["worktree"]["path"]
        .as_str()
        .expect("a Worktree")
        .to_owned();
    run.door_client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    (id, path)
}

#[tokio::test(flavor = "multi_thread")]
async fn scl10306a_a_stopped_child_with_a_clean_pushed_worktree_is_cleared_with_a_restore_link() {
    let run = Run::start().await;
    let (id, _) = stopped_child(&run, "clean").await;
    let result = run.clear(&[&id], &[]).await;
    assert!(reasons(&result).is_empty(), "{result}");
    assert!(!run.rail_ids().await.contains(&id));
    let summary = result["summary"].as_str().unwrap();
    assert!(summary.contains("Restore: roundup://"), "{summary}");
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa17_the_settled_note_gives_the_project_and_a_door_restores_with_only_the_note() {
    let run = Run::start().await;
    run.pad("alpha").await;
    run.pad("beta").await;
    run.agent("one").await;
    run.settle().await;
    let body = run.settled_body(0).await;
    let line = body
        .split("Cleared 2 Pads in project ")
        .nth(1)
        .expect(&body);
    let project = line.split(':').next().unwrap();
    for name in ["alpha", "beta"] {
        run.door_client
            .request(
                "pad.restore",
                json!({"project": project, "operation": restore_key(&body, name)}),
            )
            .await
            .unwrap();
    }
    let mut names = run.pad_names().await;
    names.sort();
    assert_eq!(names, ["alpha", "beta"]);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl10306b_a_stopped_child_whose_worktree_another_agent_adopted_is_cleared_and_the_worktree_stays()
 {
    let run = Run::start().await;
    let (id, path) = stopped_child(&run, "handed").await;
    std::fs::write(Path::new(&path).join("work.txt"), "unsaved").unwrap();
    let adopter = run.agent("adopter").await;
    rusqlite::Connection::open(run.dir.path().join("data/project.db"))
        .unwrap()
        .execute(
            "UPDATE nodes SET worktree_path = ?1, worktree_branch = ?2, worktree_base = 'main',
                    worktree_adopted = 1, worktree_state = 'ready' WHERE id = ?3",
            rusqlite::params![path, "adopted", adopter.parse::<i64>().unwrap()],
        )
        .unwrap();
    assert_eq!(run.node(&adopter).await["worktree"]["path"], path.as_str());
    let result = run.clear(&[&id], &[]).await;
    assert!(reasons(&result).is_empty(), "{result}");
    assert!(!run.rail_ids().await.contains(&id));
    assert!(Path::new(&path).join("work.txt").exists());
    let summary = result["summary"].as_str().unwrap();
    assert!(summary.contains("Restore: roundup://"), "{summary}");
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl10306c_a_stopped_child_with_uncommitted_changes_is_refused_as_dirty_worktree() {
    let run = Run::start().await;
    let (id, path) = stopped_child(&run, "dirty").await;
    std::fs::write(Path::new(&path).join("work.txt"), "unsaved").unwrap();
    let result = run.clear(&[&id], &[]).await;
    assert_eq!(
        reasons(&result),
        [("dirty".to_owned(), "dirty_worktree".to_owned())]
    );
    assert!(run.rail_ids().await.contains(&id));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl10306d_a_stopped_child_with_an_unpushed_commit_is_refused_as_unlanded() {
    let run = Run::start().await;
    let (id, path) = stopped_child(&run, "ahead").await;
    std::fs::write(Path::new(&path).join("work.txt"), "done").unwrap();
    git(Path::new(&path), &["add", "-A"]);
    git(Path::new(&path), &["commit", "-q", "-m", "work"]);
    let result = run.clear(&[&id], &[]).await;
    assert_eq!(
        reasons(&result),
        [("ahead".to_owned(), "unlanded".to_owned())]
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa17_a_failed_first_send_keeps_the_cleared_pads_for_the_next_note() {
    let run = Run::start_with(Some("daemon_note")).await;
    run.pad("alpha").await;
    run.pad("beta").await;
    run.agent("one").await;
    run.call("todo.create", json!({"title": "pass"})).await;
    run.call("todo.create", json!({"title": "again"})).await;
    tokio::time::timeout(BOUND, async {
        while run.notes("[settled]").await == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("no [settled] note after the failed send");
    let body = run.settled_body(0).await;
    assert!(body.contains("Cleared 2 Pads in project "), "{body}");
    for name in ["alpha", "beta"] {
        restore_key(&body, name);
    }
    assert!(run.pad_names().await.is_empty());
    assert_eq!(
        run.call("pad.cleared", Value::Null)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn pa18_a_failed_send_after_a_clear_of_nothing_lists_no_earlier_pads() {
    let run = Run::start_with(Some("daemon_note")).await;
    rusqlite::Connection::open(run.dir.path().join("data").join("project.db"))
        .unwrap()
        .execute(
            "INSERT INTO pad_settle_clears(workstream, at, kept, pads) VALUES(?1, 1, 0, ?2)",
            rusqlite::params![
                run.door,
                r#"[{"name":"old","operation":"settled-old-1-0","restored":false}]"#
            ],
        )
        .unwrap();
    run.agent("one").await;
    run.call("todo.create", json!({"title": "pass"})).await;
    run.call("todo.create", json!({"title": "again"})).await;
    tokio::time::timeout(BOUND, async {
        while run.notes("[settled]").await == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("no [settled] note after the failed send");
    let body = run.settled_body(0).await;
    assert!(!body.contains("Cleared"), "{body}");
    assert!(!body.contains("old"), "{body}");
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11655a_an_unmatched_name_is_refused_and_the_finished_child_still_clears() {
    let run = Run::start().await;
    let finished = run.agent("Finish PR").await;
    run.settle().await;

    let result = run.clear(&["Check Really Runs", "Finish PR"], &[]).await;
    assert_eq!(
        reasons(&result),
        [(
            "Check Really Runs".to_owned(),
            "not_in_workstream".to_owned()
        )]
    );
    assert_eq!(result["refused"][0]["kind"], "agent");
    let cleared = result["cleared"].as_array().unwrap();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0]["id"], finished);
    assert!(!run.rail_ids().await.contains(&finished));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11655c_an_ambiguous_name_is_still_a_conflict() {
    let run = Run::start().await;
    run.agent("twin").await;
    let other = run
        .call("rail.createWorkstream", json!({"name": "Other"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call(
        "agent.spawn",
        json!({"name": "twin", "parent": other, "cwd": run.dir.path()}),
    )
    .await;
    run.settle().await;

    let error = run
        .door_client
        .request(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": ["twin"], "todos": []}),
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("ambiguous Agent"), "{error:?}");
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11742a_an_empty_clear_succeeds_and_clears_nothing() {
    let run = Run::start().await;
    let finished = run.agent("Finish PR").await;
    run.settle().await;

    let result = run.clear(&[], &[]).await;
    assert_eq!(result["cleared"].as_array().unwrap().len(), 0);
    assert_eq!(result["refused"].as_array().unwrap().len(), 0);
    assert_eq!(result["summary"], "Cleared nothing.");
    assert!(run.rail_ids().await.contains(&finished));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11742b_an_empty_clear_from_a_non_door_is_still_forbidden() {
    let run = Run::start().await;
    let error = run
        .user
        .request(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": [], "todos": []}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::FORBIDDEN, "{error:?}");
    run.finish().await;
}
