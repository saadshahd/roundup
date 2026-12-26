use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const STALL_MS: i64 = 10 * 60 * 1000;
const BOUND: Duration = Duration::from_secs(5);

struct Run {
    client: Client,
    door: String,
    dir: tempfile::TempDir,
}

impl Run {
    async fn call(&self, method: &str, params: Value) -> Value {
        self.client.request(method, params).await.unwrap()
    }

    async fn node(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    }

    async fn signal(&self, id: &str, payload: Value) {
        let attempt = self.node(id).await["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":payload}),
        )
        .await;
    }

    async fn spawn(&self, name: &str) -> String {
        let node = self
            .call(
                "agent.spawn",
                json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"engine":"agy"}),
            )
            .await;
        node["id"].as_str().unwrap().to_owned()
    }

    async fn pass(&self) {
        self.call("todo.create", json!({"title":"pass"})).await;
    }

    async fn notes(&self, tag: &str) -> Vec<String> {
        self.call("message.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| {
                m["to"] == self.door.as_str() && m["from"] == json!(contracts::Actor::daemon())
            })
            .filter_map(|m| m["body"].as_str())
            .filter(|b| b.starts_with(tag))
            .map(str::to_owned)
            .collect()
    }

    async fn note_naming(&self, tag: &str, name: &str) -> String {
        tokio::time::timeout(BOUND, async {
            loop {
                if let Some(note) = self.notes(tag).await.into_iter().find(|b| b.contains(name)) {
                    return note;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {tag} note naming {name}"))
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "the fake agy is chosen by the process environment, so the test re-runs itself once with it set"
)]
fn isolated(name: &str) -> bool {
    if std::env::var_os("AY25_INNER").is_none() {
        let home = tempfile::tempdir().unwrap();
        let agy = home.path().join("agy");
        std::fs::write(&agy, "#!/bin/sh\nwhile read line; do :; done\n").unwrap();
        std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("ay25_agy_stalled_note::{name}")])
            .env("AY25_INNER", "1")
            .env("ROUNDUP_AGY_BIN", &agy)
            .env("ROUNDUP_AGY_DIR", std::env::temp_dir())
            .status()
            .unwrap();
        assert!(status.success());
        return true;
    }
    false
}

#[tokio::test]
async fn ay25_a_door_gets_a_stalled_note_for_an_agy_child() {
    if isolated("ay25_a_door_gets_a_stalled_note_for_an_agy_child") {
        return;
    }
    scenario(false).await;
}

#[tokio::test]
async fn ay25_slept_time_is_not_quiet_time() {
    if isolated("ay25_slept_time_is_not_quiet_time") {
        return;
    }
    scenario(true).await;
}

async fn scenario(slept: bool) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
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
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let asleep = Arc::new(AtomicI64::new(0));
    let slept_ms = Arc::clone(&asleep);
    let (daemon, watchers) = rupd::test_support::daemon_with_awake_clock(
        project,
        &project.join("data"),
        launcher,
        move || clock.load(Ordering::SeqCst),
        {
            let clock = Arc::clone(&now);
            move || clock.load(Ordering::SeqCst) - slept_ms.load(Ordering::SeqCst)
        },
    );
    let daemon = Arc::new(daemon);
    let socket = project.join("rupd.sock");
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    let client = Client::connect(&socket).await.unwrap();
    let mut run = Run {
        client,
        door: String::new(),
        dir,
    };
    run.door = run
        .call("rail.createWorkstream", json!({"name":"Ship"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call("rail.startDoor", json!({"id":run.door})).await;
    let door = run.door.clone();
    run.signal(&door, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;

    let child = run.spawn("quiet-one").await;
    run.signal(
        &child,
        json!({"hookEventName":"PreInvocation","lastUserInput":"go","invocationNum":0}),
    )
    .await;
    if slept {
        let night = 17 * 3600 * 1000;
        now.store(night, Ordering::SeqCst);
        asleep.store(night, Ordering::SeqCst);
        run.pass().await;
        assert!(run.notes("[stalled]").await.is_empty());
        now.store(night + STALL_MS + 2, Ordering::SeqCst);
    } else {
        now.store(STALL_MS + 2, Ordering::SeqCst);
    }
    run.pass().await;
    run.note_naming("[stalled]", "quiet-one").await;
    server.abort();
    daemon.stop_terminals().await.unwrap();
}
