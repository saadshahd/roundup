#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{KEEPS_WHAT_IT_IS_TOLD, Served};
use std::os::unix::fs::PermissionsExt;

use rpc::Client;
use serde_json::{Value, json};

struct Run {
    served: Served,
    dir: tempfile::TempDir,
    spawner: Client,
    door: String,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let served = Served::start(dir.path(), KEEPS_WHAT_IT_IS_TOLD, || 1).await;
        let door = served.workstream("Ship").await;
        let spawner = served.as_agent(&door).await;
        Self {
            served,
            dir,
            spawner,
            door,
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

    async fn exhaust(&self, id: &str) {
        for payload in [
            json!({"hook_event_name":"UserPromptSubmit"}),
            json!({"hook_event_name":"StopFailure","error":"rate_limit","resets_at":4_102_444_800_000_i64}),
        ] {
            self.served.signal(id, payload).await;
        }
    }

    async fn agents(&self) -> Vec<Value> {
        let mut tree = self.served.tree().await;
        tree.retain(|node| node["kind"] == "agent");
        tree
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn srr1_a_reported_job_ended_by_the_quota_guard_starts_no_replacement() {
    if !std::env::current_dir().unwrap().join("opencode").is_file() {
        let stubs = tempfile::tempdir().unwrap();
        for name in ["opencode", "codex", "agy"] {
            let stub = stubs.path().join(name);
            std::fs::write(
                &stub,
                "#!/bin/sh\nwhile [ -d \"$(dirname \"$0\")\" ]; do sleep 0.2; done\n",
            )
            .unwrap();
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
    let (silent, _) = run.job("stopped").await;
    rupd::test_support::record_report(&run.served.daemon, &reported, &attempt);
    run.exhaust(&reported).await;
    run.exhaust(&silent).await;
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
}
