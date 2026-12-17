#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const BOUND: Duration = Duration::from_secs(10);

struct Run {
    client: Client,
    daemon: Arc<rupd::Daemon>,
    now: Arc<AtomicI64>,
    dir: tempfile::TempDir,
    job: String,
    attempt: String,
    _server: tokio::task::JoinHandle<()>,
}

async fn tree(client: &Client) -> Vec<Value> {
    client
        .request("rail.tree", Value::Null)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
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
        let now = Arc::new(AtomicI64::new(1));
        let clock = Arc::clone(&now);
        let (daemon, watchers) = rupd::test_support::daemon_with_clock(
            project,
            &project.join("data"),
            launcher,
            move || clock.load(Ordering::SeqCst),
        );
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
        let node = spawner
            .request(
                "agent.spawn",
                json!({"name":"sweep","parent":door,"cwd":project,"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        Self {
            client,
            daemon,
            now,
            dir,
            job: node["id"].as_str().unwrap().to_owned(),
            attempt: node["attempt"].as_str().unwrap().to_owned(),
            _server: server,
        }
    }

    async fn stop_over_threshold(&self) {
        self.client
            .request(
                "agent.signal",
                json!({"id":self.job,"attempt":self.attempt,"payload":{"hook_event_name":"Stop",
                    "usage":{"input_tokens":125000}}}),
            )
            .await
            .unwrap();
    }

    fn report(&self) {
        rupd::test_support::record_report(&self.daemon, &self.job, &self.attempt);
    }

    async fn write_note(&self) {
        let name = format!("note-{}", self.job);
        tokio::time::timeout(BOUND, async {
            loop {
                let text = json!({"name": name, "text": "Next step: finish the sweep"});
                if self.client.request("pad.create", text).await.is_ok() {
                    return;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
    }

    async fn advance(&self, ms: i64) {
        let mut tick = tokio::time::interval(Duration::from_millis(60));
        for _ in 0..(ms / 1000) {
            self.now.fetch_add(1000, Ordering::SeqCst);
            tick.tick().await;
        }
    }

    async fn agents_other_than_job(&self) -> usize {
        tree(&self.client)
            .await
            .iter()
            .filter(|n| n["kind"] == "agent" && n["id"] != self.job.as_str())
            .count()
    }

    async fn job_on_rail(&self) -> bool {
        tree(&self.client)
            .await
            .iter()
            .any(|n| n["id"] == self.job.as_str())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cc8_a_job_that_reported_gets_no_fresh_agent_over_the_threshold() {
    let run = Run::start().await;
    run.report();
    run.stop_over_threshold().await;
    run.write_note().await;
    run.advance(10_000).await;
    assert!(run.job_on_rail().await, "no hand-off stops the Job");
    assert_eq!(run.agents_other_than_job().await, 0);
    let asked = std::fs::read_to_string(run.dir.path().join("asked")).unwrap_or_default();
    assert!(asked.is_empty(), "no note is asked: {asked}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cc8_a_report_that_lands_after_the_ask_starts_no_fresh_agent() {
    let run = Run::start().await;
    run.stop_over_threshold().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    run.report();
    run.write_note().await;
    run.advance(10_000).await;
    assert!(run.job_on_rail().await);
    assert_eq!(run.agents_other_than_job().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn cc8_a_job_that_stopped_before_reporting_still_gets_one_fresh_agent() {
    let run = Run::start().await;
    run.stop_over_threshold().await;
    run.write_note().await;
    run.advance(10_000).await;
    tokio::time::timeout(BOUND, async {
        loop {
            if !run.job_on_rail().await && run.agents_other_than_job().await > 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a fresh Agent takes the Job's place");
    assert_eq!(run.agents_other_than_job().await, 1);
}
