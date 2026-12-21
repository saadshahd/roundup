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
                json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"role":"job","engine":"auto","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        (
            node["id"].as_str().unwrap().to_owned(),
            node["attempt"].as_str().unwrap().to_owned(),
        )
    }

    async fn exhaust(&self, id: &str, attempt: &str) {
        for payload in [
            json!({"hook_event_name":"UserPromptSubmit"}),
            json!({"hook_event_name":"StopFailure","error":"rate_limit","resets_at":4_102_444_800_000_i64}),
        ] {
            self.client
                .request(
                    "agent.signal",
                    json!({"id":id,"attempt":attempt,"payload":payload}),
                )
                .await
                .unwrap();
        }
    }

    async fn agents(&self) -> Vec<Value> {
        self.client
            .request("rail.tree", Value::Null)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|n| n["kind"] == "agent")
            .cloned()
            .collect()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn srr1_a_reported_job_ended_by_the_quota_guard_starts_no_replacement() {
    if !std::env::current_dir().unwrap().join("opencode").is_file() {
        let stubs = tempfile::tempdir().unwrap();
        for name in ["opencode", "codex", "agy"] {
            let stub = stubs.path().join(name);
            std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
            std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = format!("{}:/usr/local/bin:/usr/bin:/bin", stubs.path().display());
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "srr1_a_reported_job_ended_by_the_quota_guard_starts_no_replacement",
            ])
            .current_dir(stubs.path())
            .env("PATH", path)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let run = Run::start().await;
    let (reported, attempt) = run.job("done").await;
    let (silent, silent_attempt) = run.job("stopped").await;
    rupd::test_support::record_report(&run.daemon, &reported, &attempt);
    run.exhaust(&reported, &attempt).await;
    run.exhaust(&silent, &silent_attempt).await;
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while run.agents().await.iter().any(|n| n["id"] == silent) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the unreported Job is replaced");
    let agents = run.agents().await;
    assert!(agents.iter().any(|n| n["id"] == reported), "{agents:?}");
    assert_eq!(agents.len(), 2, "{agents:?}");
    // The replacement runs an engine stub; ending it here leaves no process for the run to find.
    run.daemon.stop_terminals().await.unwrap();
}
