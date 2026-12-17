#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

struct Run {
    client: Client,
    daemon: Arc<rupd::Daemon>,
    dir: tempfile::TempDir,
    spawner: Client,
    door: String,
    _server: tokio::task::JoinHandle<()>,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let fake = project.join("fake-claude");
        let script = "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\ncat >> \"$(dirname \"$0\")/asked\"\n";
        std::fs::write(&fake, script).unwrap();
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
        let listener = UnixListener::bind(&socket).unwrap();
        let served = Arc::clone(&daemon);
        let server = tokio::spawn(async move {
            let _ = rupd::serve(listener, served, watchers).await;
        });
        let client = Client::connect(&socket).await.unwrap();
        let door = client
            .request("rail.createWorkstream", json!({"name":"Ship"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let spawner = Client::connect(&socket).await.unwrap();
        spawner
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":door,"parent":null}}),
            )
            .await
            .unwrap();
        Self {
            client,
            daemon,
            dir,
            spawner,
            door,
            _server: server,
        }
    }

    async fn job(&self, name: &str) -> (String, String) {
        let node = self
            .spawner
            .request(
                "agent.spawn",
                json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        let id = node["id"].as_str().unwrap().to_owned();
        self.client
            .request("agent.stop", json!({"id": id}))
            .await
            .unwrap();
        self.client
            .request(
                "pad.create",
                json!({"name": format!("note-{id}"), "text": "Next step: finish"}),
            )
            .await
            .unwrap();
        (id, node["attempt"].as_str().unwrap().to_owned())
    }

    async fn on_rail(&self, id: &str) -> bool {
        self.client
            .request("rail.tree", Value::Null)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == id)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ho1_a_scope_pickup_skips_a_job_that_reported() {
    let run = Run::start().await;
    let (reported, attempt) = run.job("done").await;
    let (silent, _) = run.job("stopped").await;
    rupd::test_support::record_report(&run.daemon, &reported, &attempt);
    let out = run
        .client
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    let started = out["started"].as_array().unwrap();
    assert_eq!(started.len(), 1, "{out}");
    assert_eq!(out["failed"].as_array().unwrap().len(), 0, "{out}");
    assert!(
        run.on_rail(&reported).await,
        "the reported Job keeps its place"
    );
    assert!(!run.on_rail(&silent).await, "the stopped Job is replaced");
    let one = run
        .client
        .request("agent.pickUp", json!({"id": reported}))
        .await
        .unwrap();
    assert_ne!(
        one["id"],
        reported.as_str(),
        "an explicit Pick up still starts"
    );
}
