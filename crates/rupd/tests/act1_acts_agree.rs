use crate::in_process;
use in_process::{KEEPS_WHAT_IT_IS_TOLD, Served};

use rpc::Client;
use serde_json::{Value, json};
use std::time::Duration;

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
        (
            node["id"].as_str().unwrap().to_owned(),
            node["attempt"].as_str().unwrap().to_owned(),
        )
    }

    async fn stopped_job(&self, name: &str) -> (String, String) {
        let (id, attempt) = self.job(name).await;
        self.served.call("agent.stop", json!({"id": id})).await;
        (id, attempt)
    }

    async fn settled(&self, id: &str, field: &str, want: bool) {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                tick.tick().await;
                let node = self.served.node(id).await;
                if node.is_some_and(|node| node[field].as_bool() == Some(want)) {
                    return;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{id}: {field} never became {want}"));
    }

    async fn field(&self, id: &str, field: &str) -> bool {
        let node: Value = self.served.node(id).await.unwrap();
        node[field].as_bool().unwrap_or(false)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn act1a_the_tree_and_the_call_agree() {
    let run = Run::start().await;
    let (needs, _) = run.job("needs").await;
    let (open, _) = run.job("open").await;
    let (reported, done) = run.job("reported").await;
    rupd::test_support::record_report(&run.served.daemon, &reported, &done);
    run.served
        .daemon
        .set_agent_status_for_test(&needs, contracts::Kind::NeedsYou);
    run.settled(&reported, "can_call_it_a_day", true).await;
    let day = run
        .served
        .call("agent.callItADay", json!({"scope": "project"}))
        .await;
    let asked: Vec<String> = day["asked"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    for id in [&needs, &open, &reported] {
        assert_eq!(
            run.field(id, "can_call_it_a_day").await,
            asked.contains(id),
            "{id}: {day}"
        );
    }
    assert!(!run.field(&needs, "can_call_it_a_day").await, "needs you");
    assert!(!run.field(&open, "can_call_it_a_day").await, "open job");
}

#[tokio::test(flavor = "multi_thread")]
async fn act1c_the_tree_and_pick_up_agree() {
    let run = Run::start().await;
    let (noted, _) = run.stopped_job("noted").await;
    let (bare, _) = run.stopped_job("bare").await;
    let (reported, attempt) = run.stopped_job("reported").await;
    run.served.write_note(&noted).await;
    run.served.write_note(&reported).await;
    rupd::test_support::record_report(&run.served.daemon, &reported, &attempt);
    run.settled(&noted, "can_pick_up", true).await;
    run.settled(&reported, "can_pick_up", false).await;
    let ids = [noted.clone(), bare.clone(), reported.clone()];
    let mut agrees = Vec::new();
    for id in &ids {
        agrees.push((id.clone(), run.field(id, "can_pick_up").await));
    }
    let out = run
        .served
        .call("agent.pickUp", json!({"scope": "project"}))
        .await;
    let started = out["started"].as_array().unwrap();
    assert_eq!(started.len(), 1, "{out}");
    for (id, field) in agrees {
        let is_started = out["started"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == id.as_str());
        assert_eq!(field, is_started || id == noted, "{id}: {out}");
    }
    assert!(!run.field(&bare, "can_pick_up").await);
}
