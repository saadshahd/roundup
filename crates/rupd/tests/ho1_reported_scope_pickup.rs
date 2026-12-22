#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{KEEPS_WHAT_IT_IS_TOLD, Served};

use rpc::Client;
use serde_json::json;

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
                json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        let id = node["id"].as_str().unwrap().to_owned();
        self.served.call("agent.stop", json!({"id": id})).await;
        self.served.write_note(&id).await;
        (id, node["attempt"].as_str().unwrap().to_owned())
    }

    async fn on_rail(&self, id: &str) -> bool {
        self.served.node(id).await.is_some()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn ho1_a_scope_pickup_skips_a_job_that_reported() {
    let run = Run::start().await;
    let (reported, attempt) = run.job("done").await;
    let (silent, _) = run.job("stopped").await;
    rupd::test_support::record_report(&run.served.daemon, &reported, &attempt);
    let out = run
        .served
        .call("agent.pickUp", json!({"scope": "project"}))
        .await;
    let started = out["started"].as_array().unwrap();
    assert_eq!(started.len(), 1, "{out}");
    assert_eq!(out["failed"].as_array().unwrap().len(), 0, "{out}");
    assert!(
        run.on_rail(&reported).await,
        "the reported Job keeps its place"
    );
    assert!(!run.on_rail(&silent).await, "the stopped Job is replaced");
    let one = run
        .served
        .call("agent.pickUp", json!({"id": reported}))
        .await;
    assert_ne!(
        one["id"],
        reported.as_str(),
        "an explicit Pick up still starts"
    );
}
