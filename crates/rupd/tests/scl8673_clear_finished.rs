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
        let (daemon, watchers) =
            rupd::test_support::daemon_with_clock(project, &project.join("data"), launcher, || 1);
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

    fn link(&self, pad: &str) -> String {
        contracts::link::object_link("pad", pad, &self.key)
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

    async fn clear(&self, agents: &[&str], todos: &[u32], pads: &[&str]) -> Value {
        self.door_client
            .request(
                "workstream.clear_finished",
                json!({"id": self.door, "agents": agents, "todos": todos, "pads": pads}),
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

    async fn pad_names(&self) -> Vec<String> {
        let pads = self.call("pad.list", Value::Null).await;
        pads.as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn removal_projects(&self) -> (String, String) {
        let shelf = self
            .call("rail.createWorkstream", json!({"name": "Probe"}))
            .await;
        let rail = self
            .call(
                "rail.remove",
                json!({"id": shelf["id"], "operation": "probe-rail"}),
            )
            .await;
        self.call("pad.create", json!({"name": "probe", "text": "x"}))
            .await;
        let pad = self
            .call(
                "pad.delete",
                json!({"name": "probe", "operation": "probe-pad"}),
            )
            .await;
        (
            rail["deletion"]["project"].as_str().unwrap().to_owned(),
            pad["project"].as_str().unwrap().to_owned(),
        )
    }

    async fn settled_notes(&self) -> usize {
        let mut seen = self.notes("[settled]").await;
        let mut quiet = 0;
        while quiet < 200 {
            tokio::task::yield_now().await;
            let now = self.notes("[settled]").await;
            quiet = if now == seen { quiet + 1 } else { 0 };
            seen = now;
        }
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
    linked: String,
    free: String,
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
    let linked = "linked";
    run.pad(linked).await;
    run.call("todo.addRef", json!({"id": open, "url": run.link(linked)}))
        .await;
    run.pad("free").await;
    run.settle().await;
    run.asks(&asking).await;
    let told = run.settled_notes().await;
    let mut agents: Vec<&str> = landed.iter().map(String::as_str).collect();
    agents.extend([unlanded.as_str(), asking.as_str()]);
    let todos: Vec<u32> = done.iter().copied().chain([open]).collect();
    let result = run.clear(&agents, &todos, &[linked, "free"]).await;
    Scene {
        landed,
        unlanded,
        asking,
        done,
        open,
        linked: linked.into(),
        free: "free".into(),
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
    let pads = run.pad_names().await;
    assert!(pads.contains(&s.linked) && !pads.contains(&s.free));
    assert_eq!(
        reasons(&s.result),
        [
            ("unlanded".to_owned(), "unlanded".to_owned()),
            ("asking".to_owned(), "asking".to_owned()),
            ("open".to_owned(), "open_todo".to_owned()),
            ("linked".to_owned(), "linked_by_open_todo".to_owned()),
        ]
    );
    let summary = s.result["summary"].as_str().unwrap();
    assert!(
        summary.starts_with("Cleared 3 Agents, 4 Todos, 1 Pad. Restore: roundup://"),
        "{summary}"
    );

    run.call("todo.create", json!({"title": "pass"})).await;
    assert_eq!(run.settled_notes().await, told);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8673d_restore_brings_every_cleared_item_back() {
    let run = Run::start().await;
    let (rail_project, pad_project) = run.removal_projects().await;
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
    run.call(
        "pad.restore",
        json!({"project": pad_project, "operation": format!("{operation}-pad-0")}),
    )
    .await;

    let rail = run.rail_ids().await;
    assert!(s.landed.iter().all(|id| rail.contains(id)));
    let todos = run.todo_ids().await;
    assert!(s.done.iter().all(|id| todos.contains(id)));
    assert!(run.pad_names().await.contains(&s.free));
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
    run.pad("shown").await;
    run.call(
        "message.send",
        json!({"to": run.door, "kind": "note", "body": format!("see {}", run.link("shown"))}),
    )
    .await;
    let published = run.pad("published").await;
    run.call(
        "deliverable.publish",
        json!({"key": "report", "title": "Report", "target": {
            "kind": "pad", "name": "published",
            "incarnation": published["incarnation"], "revision": published["revision"]}}),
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

    let result = run
        .clear(
            &[&prompt, &job, &stranger],
            &[blocker],
            &["shown", "published"],
        )
        .await;
    assert_eq!(
        reasons(&result),
        [
            ("prompt".to_owned(), "asking".to_owned()),
            ("job".to_owned(), "not_finished".to_owned()),
            ("stranger".to_owned(), "not_in_workstream".to_owned()),
            ("blocker".to_owned(), "blocker_of_open_todo".to_owned()),
            ("shown".to_owned(), "shown_message".to_owned()),
            ("published".to_owned(), "deliverable".to_owned()),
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
    assert_eq!(
        (
            kinds("agent", true),
            kinds("todo", true),
            kinds("pad", true)
        ),
        (3, 4, 1)
    );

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

#[tokio::test(flavor = "multi_thread")]
async fn scl8738_an_expired_first_pad_does_not_hide_the_next() {
    let run = Run::start().await;
    run.pad("first").await;
    run.pad("second").await;
    let result = run.clear(&[], &[], &["first", "second"]).await;
    let operation = result["operation"].as_str().unwrap();

    let db = rusqlite::Connection::open(run.dir.path().join("data/project.db")).unwrap();
    let expired = db
        .execute(
            "DELETE FROM pad_deletions WHERE operation = ?1",
            [format!("client:{operation}-pad-0")],
        )
        .unwrap();
    assert_eq!(expired, 1);

    let read = run
        .call("link.read", json!({"url": restore_link(&run, operation)}))
        .await;
    let items: Vec<(String, bool)> = read["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["operation"].as_str().unwrap().to_owned(),
                i["restorable"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        items,
        [
            (format!("{operation}-pad-0"), false),
            (format!("{operation}-pad-1"), true),
        ]
    );
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl8775_a_run_of_expired_pads_does_not_hide_a_later_one() {
    let run = Run::start().await;
    let names: Vec<String> = (0..40).map(|n| format!("p{n}")).collect();
    for name in &names {
        run.pad(name).await;
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let result = run.clear(&[], &[], &refs).await;
    let operation = result["operation"].as_str().unwrap();

    let db = rusqlite::Connection::open(run.dir.path().join("data/project.db")).unwrap();
    for at in (0..32).chain(33..40) {
        db.execute(
            "DELETE FROM pad_deletions WHERE operation = ?1",
            [format!("client:{operation}-pad-{at}")],
        )
        .unwrap();
    }
    let read = run
        .call("link.read", json!({"url": restore_link(&run, operation)}))
        .await;
    let items: Vec<(String, bool)> = read["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["operation"].as_str().unwrap().to_owned(),
                i["restorable"].as_bool().unwrap(),
            )
        })
        .collect();
    let expected: Vec<(String, bool)> = (0..40)
        .map(|at| (format!("{operation}-pad-{at}"), at == 32))
        .collect();
    assert_eq!(items, expected);
    run.finish().await;
}
