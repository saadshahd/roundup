#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{HOLDS_ITS_TERMINAL, Served, advance};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(10);

struct Run {
    served: Served,
    now: Arc<AtomicI64>,
    dir: tempfile::TempDir,
    old: String,
}

impl Run {
    async fn start() -> Self {
        Self::start_with(HOLDS_ITS_TERMINAL).await
    }

    async fn start_with(body: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let now = Arc::new(AtomicI64::new(1));
        let clock = Arc::clone(&now);
        let served = Served::start(project, body, move || clock.load(Ordering::SeqCst)).await;
        let old = served
            .call(
                "agent.spawn",
                json!({"name":"worker","cwd":project,"parent":null,
                    "order":{"kind":"work","title":"Sweep","ask":"sweep the data","done":"it is swept","limits":["no deploy"]}}),
            )
            .await["id"]
            .as_str()
            .unwrap()
            .to_owned();
        served
            .signal(
                &old,
                json!({"hook_event_name":"Stop","usage":{"input_tokens":125000}}),
            )
            .await;
        Self {
            served,
            now,
            dir,
            old,
        }
    }

    fn refuse_launches(&self) {
        let dir = self.dir.path();
        std::fs::rename(dir.join("fake-claude"), dir.join("fake-claude.off")).unwrap();
    }

    fn restore_launches(&self) {
        let dir = self.dir.path();
        std::fs::rename(dir.join("fake-claude.off"), dir.join("fake-claude")).unwrap();
    }

    async fn old_node(&self) -> Option<Value> {
        self.served.node(&self.old).await
    }
}

async fn fresh_agents(run: &Run) -> usize {
    run.served
        .tree()
        .await
        .iter()
        .filter(|n| n["id"] != run.old.as_str())
        .count()
}

async fn wait_for_fresh_agent(run: &Run) {
    tokio::time::timeout(BOUND, async {
        loop {
            if run.old_node().await.is_none() && fresh_agents(run).await > 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a fresh Agent takes the old one's place");
}

#[tokio::test]
async fn cc6_a_late_exit_event_still_starts_the_fresh_agent() {
    let run = Run::start_with(
        "trap '' TERM HUP INT\nwhile [ ! -e \"$(dirname \"$0\")/release\" ]; do sleep 0.05; done\n",
    )
    .await;
    run.served.write_note(&run.old).await;
    advance(&run.now, 10_000).await;
    assert!(
        run.old_node().await.is_some(),
        "the old Agent stays until the fresh one starts"
    );
    std::fs::write(run.dir.path().join("release"), "").unwrap();
    advance(&run.now, 10_000).await;
    wait_for_fresh_agent(&run).await;
    assert_eq!(fresh_agents(&run).await, 1);
}

#[tokio::test]
async fn cc6_a_failed_pad_read_is_retried_and_starts_the_fresh_agent() {
    let run = Run::start().await;
    run.served.write_note(&run.old).await;
    run.served.lose_note(&run.old).await;
    advance(&run.now, 10_000).await;
    run.served.write_note(&run.old).await;
    advance(&run.now, 10_000).await;
    wait_for_fresh_agent(&run).await;
    assert_eq!(fresh_agents(&run).await, 1, "one fresh Agent, never two");
}

#[tokio::test]
async fn cc6_a_hand_off_that_never_starts_shows_error_on_the_rail_and_keeps_the_note() {
    let run = Run::start().await;
    run.served.write_note(&run.old).await;
    run.refuse_launches();
    advance(&run.now, 70_000).await;
    let node = run
        .old_node()
        .await
        .expect("the old Agent stays on the Rail");
    assert_eq!(node["status"]["kind"], "error", "{node}");
    assert!(
        !node["status"]["label"].as_str().unwrap().is_empty(),
        "{node}"
    );
    let note = run
        .served
        .client
        .request("pad.read", json!({"name": format!("note-{}", run.old)}))
        .await
        .unwrap();
    assert_eq!(note["text"], "Next step: finish the sweep");
}

#[tokio::test]
async fn cc6_the_size_record_survives_until_the_fresh_agent_starts() {
    let run = Run::start().await;
    run.served.write_note(&run.old).await;
    run.refuse_launches();
    advance(&run.now, 70_000).await;
    assert_eq!(run.old_node().await.unwrap()["status"]["kind"], "error");
    let before = run.served.tree().await.len();
    run.served
        .client
        .request(
            "agent.signal",
            json!({"id":run.old,"attempt":1,"payload":{"hook_event_name":"Stop"}}),
        )
        .await
        .ok();
    advance(&run.now, 5_000).await;
    assert_eq!(run.served.tree().await.len(), before, "no further hand-off");
    assert_eq!(run.old_node().await.unwrap()["status"]["kind"], "error");
    run.restore_launches();
    let fresh = run
        .served
        .client
        .request("agent.pickUp", json!({"id": run.old}))
        .await
        .unwrap();
    assert_ne!(fresh["id"], run.old.as_str());
    assert_eq!(fresh_agents(&run).await, 1);
}
