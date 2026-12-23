#![allow(dead_code)]

use rpc::Client;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use tokio::net::UnixListener;
use tokio::task::JoinHandle;

pub const HOLDS_ITS_TERMINAL: &str = "while read line; do :; done\n";
pub const KEEPS_WHAT_IT_IS_TOLD: &str = "stty -icanon; cat >> \"$(dirname \"$0\")/asked\"\n";

pub struct Served {
    pub client: Client,
    pub daemon: Arc<rupd::Daemon>,
    pub server: JoinHandle<std::io::Result<()>>,
    socket: PathBuf,
}

pub fn launcher(project: &Path, claude: &str) -> agents::claude_code::Launcher {
    let fake = project.join("fake-claude");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\n{claude}"
    );
    std::fs::write(&fake, script).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    )
}

pub async fn advance(now: &AtomicI64, ms: i64) {
    let mut tick = tokio::time::interval(Duration::from_millis(60));
    for _ in 0..(ms / 1000) {
        now.fetch_add(1000, Ordering::SeqCst);
        tick.tick().await;
    }
}

impl Served {
    pub async fn start(
        project: &Path,
        claude: &str,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self {
        let launcher = launcher(project, claude);
        let data = project.join("data");
        let opened = rupd::test_support::daemon_with_clock(project, &data, launcher, clock);
        Self::serve(project, opened).await
    }

    pub async fn serve(project: &Path, (daemon, watchers): (rupd::Daemon, rupd::Watchers)) -> Self {
        let daemon = Arc::new(daemon);
        let socket = project.join("rupd.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(rupd::serve(listener, Arc::clone(&daemon), watchers));
        Self {
            client: Client::connect(&socket).await.unwrap(),
            daemon,
            server,
            socket,
        }
    }

    pub async fn call(&self, method: &str, params: Value) -> Value {
        self.client
            .request(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    pub async fn workstream(&self, name: &str) -> String {
        let made = self
            .call("rail.createWorkstream", json!({ "name": name }))
            .await;
        made["id"].as_str().unwrap().to_owned()
    }

    pub async fn as_agent(&self, id: &str) -> Client {
        let client = Client::connect(&self.socket).await.unwrap();
        client
            .request(
                "daemon.identify",
                json!({"actor": {"kind": "agent", "id": id, "parent": null}}),
            )
            .await
            .unwrap();
        client
    }

    pub async fn tree(&self) -> Vec<Value> {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array().unwrap().clone()
    }

    pub async fn node(&self, id: &str) -> Option<Value> {
        self.tree().await.into_iter().find(|node| node["id"] == id)
    }

    pub async fn signal(&self, id: &str, payload: Value) {
        let attempt = self.node(id).await.unwrap()["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await;
    }

    pub async fn write_note(&self, agent: &str) {
        let note = json!({"name": format!("note-{agent}"), "text": "Next step: finish the sweep"});
        tokio::time::timeout(Duration::from_secs(10), async {
            while self
                .client
                .request("pad.create", note.clone())
                .await
                .is_err()
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    pub async fn lose_note(&self, agent: &str) {
        self.call(
            "pad.delete",
            json!({"name": format!("note-{agent}"), "operation": "lose-note"}),
        )
        .await;
    }

    pub async fn stop(&self) {
        self.server.abort();
        self.daemon.stop_terminals().await.unwrap();
    }
}
