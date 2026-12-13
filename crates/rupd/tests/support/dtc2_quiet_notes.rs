use super::*;

pub(super) async fn door_waits_on_child(run: &Run) {
    let door = Client::connect(&run.daemon.socket).await.unwrap();
    door.request(
        "daemon.identify",
        json!({"actor":{"kind":"agent","id":run.door,"parent":null}}),
    )
    .await
    .unwrap();
    door.request("agent.wake", json!({"ids":[run.child]}))
        .await
        .unwrap();
}

impl Run {
    fn door_revision(&self) -> u32 {
        snapshots(self.dir.path())
            .iter()
            .flat_map(|v| v["nodes"].as_array().unwrap().clone())
            .filter(|n| n["id"] == self.door)
            .filter_map(|n| n["status_revision"].as_str()?.parse().ok())
            .max()
            .unwrap()
    }

    pub(super) async fn let_settled_pass(&self) {
        self.let_settled_passes(1).await;
    }

    pub(super) async fn let_settled_passes(&self, n: usize) {
        tokio::time::timeout(Duration::from_secs(40), async {
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            loop {
                tick.tick().await;
                let stored = self
                    .user
                    .request("message.list", json!({}))
                    .await
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|m| {
                        m["to"] == self.door && m["body"].as_str().unwrap().starts_with("[settled]")
                    })
                    .count();
                if stored >= n {
                    break;
                }
            }
        })
        .await
        .expect("the settled note is stored");
        let revision = tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                let tree = self.user.request("rail.tree", json!({})).await.unwrap();
                let door = tree
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|n| n["id"] == self.door)
                    .unwrap()
                    .clone();
                if door["status"]["kind"] == "idle" {
                    break door["status_revision"].as_str().unwrap().parse().unwrap();
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the Door idles after the settled note");
        self.idle(&self.door, revision).await;
        self.compared().await;
    }

    pub(super) async fn stored(&self, tag: &str) -> Vec<String> {
        self.user
            .request("message.list", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["to"] == self.door)
            .filter_map(|m| m["body"].as_str())
            .filter(|body| body.starts_with(tag))
            .map(str::to_owned)
            .collect()
    }

    pub(super) async fn wait_stored(&self, tag: &str) {
        let found = tokio::time::timeout(Duration::from_secs(40), async {
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            while self.stored(tag).await.is_empty() {
                tick.tick().await;
            }
        })
        .await;
        assert!(
            found.is_ok(),
            "no {tag} note stored: {:?}",
            self.stored("").await
        );
    }

    pub(super) async fn signal(&self, id: &str, payload: Value) {
        let tree = self.user.request("rail.tree", json!({})).await.unwrap();
        let attempt = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()["attempt"]
            .clone();
        self.user
            .request(
                "agent.signal",
                json!({"id":id,"attempt":attempt,"payload":payload}),
            )
            .await
            .unwrap();
    }

    pub(super) async fn compact(&self, id: &str) {
        self.signal(id, json!({"hook_event_name":"UserPromptSubmit"}))
            .await;
        self.signal(id, json!({"hook_event_name":"PreCompact","trigger":"auto"}))
            .await;
        self.signal(
            id,
            json!({"hook_event_name":"PostCompact","trigger":"auto","compact_summary":"s"}),
        )
        .await;
        self.signal(id, json!({"hook_event_name":"Stop"})).await;
        self.user
            .request("todo.create", json!({"title":"pass"}))
            .await
            .unwrap();
    }

    pub(super) async fn settle_quiet(&self) {
        self.compared().await;
        let attempts =
            std::fs::read_to_string(self.dir.path().join("attempts")).unwrap_or_default();
        assert!(
            !attempts
                .lines()
                .any(|op| op == "push" || op == "message.send"),
            "send attempted while the Door idles: {attempts}"
        );
    }
}

#[tokio::test]
async fn dtc2_a_status_flip_of_a_child_starts_no_door_turn() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    std::fs::write(run.dir.path().join("attempts"), "").unwrap();
    let before = run.digests().await.len();
    run.change("first").await;
    run.change("second").await;
    run.settle_quiet().await;
    assert_eq!(
        run.digests().await.len(),
        before,
        "no inbox write, no prompt"
    );
}

#[tokio::test]
async fn dtc2_a_last_line_change_of_a_child_under_a_wake_starts_no_door_turn() {
    let run = Run::start_live().await;
    let rest = run.door_revision();
    door_waits_on_child(&run).await;
    run.idle(&run.door, rest + 2).await;
    run.let_settled_pass().await;
    std::fs::write(run.dir.path().join("attempts"), "").unwrap();
    let before = run.digests().await.len();
    run.change("while waiting").await;
    run.settle_quiet().await;
    assert_eq!(
        run.digests().await.len(),
        before,
        "no inbox write, no prompt"
    );
}

#[tokio::test]
async fn dtc6_a_settled_note_starts_no_door_turn_and_rides_in_the_next_one() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let rides = |turn: &Vec<String>| turn.iter().any(|e| e.contains("[settled] Every Agent"));
    assert!(
        !super::dtc3_one_turn::rupd_turns(&run).iter().any(rides),
        "the settled note started a turn"
    );
    run.user
        .request(
            "message.send",
            json!({"to":run.door,"kind":"note","body":"next"}),
        )
        .await
        .unwrap();
    wait(|| super::dtc3_one_turn::rupd_turns(&run).iter().any(rides)).await;
}

#[tokio::test]
async fn dtc6_a_waiting_settled_note_is_not_rearmed_by_a_later_child_change() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let child = run.child.clone();
    run.signal(&child, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&child, json!({"hook_event_name":"Stop"})).await;
    run.user
        .request("todo.create", json!({"title":"pass"}))
        .await
        .unwrap();
    run.compared().await;
    assert_eq!(run.stored("[settled]").await.len(), 1, "no second note");
}

#[tokio::test]
async fn cc4_a_progress_digest_updates_the_rail_and_wakes_no_door_turn() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    std::fs::write(run.dir.path().join("attempts"), "").unwrap();
    let before = run.digests().await.len();
    run.change("progress").await;
    run.settle_quiet().await;
    assert_eq!(
        run.digests().await.len(),
        before,
        "no inbox write, no prompt"
    );
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == run.child),
        "the Rail still shows the child"
    );
}

#[tokio::test]
async fn cc4_a_blocked_finished_or_asking_child_still_wakes_the_door() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let before = run.digests().await.len();
    run.signal(&run.child, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&run.child, json!({"hook_event_name":"StopFailure"}))
        .await;
    tokio::time::timeout(Duration::from_secs(40), async {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        while run.digests().await.len() == before {
            tick.tick().await;
        }
    })
    .await
    .expect("an errored child wakes the Door");
}
