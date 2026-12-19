use super::dtc2_quiet_notes::door_waits_on_child;
use super::dtc3_one_turn::rupd_turns;
use super::dtc4_catch_up::started;
use super::*;

impl Run {
    async fn child_is(&self, kind: &str) {
        tokio::time::timeout(BOUND, async {
            loop {
                let tree = self.user.request("rail.tree", json!({})).await.unwrap();
                if tree
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n["id"] == self.child && n["status"]["kind"] == kind)
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the child shows {kind}"));
    }

    async fn child_works_then_leaves(&self) {
        self.signal(&self.child, json!({"hook_event_name":"UserPromptSubmit"}))
            .await;
        self.child_is("working").await;
        self.compared().await;
        self.user
            .request("rail.remove", json!({"id":self.child}))
            .await
            .unwrap();
        self.compared().await;
    }

    fn daemon_log(&self) -> String {
        std::fs::read_to_string(self.data.path().join("rupd.log")).unwrap_or_default()
    }

    async fn farewell_wakes(&self, before: usize) -> bool {
        tokio::time::timeout(Duration::from_secs(2), async {
            while started(self).len() == before {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .is_ok()
    }
}

#[tokio::test]
async fn dtc7_a_farewell_digest_of_a_working_child_starts_no_door_turn() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    let before = started(&run).len();
    std::fs::write(run.dir.path().join("attempts"), "").unwrap();
    run.child_works_then_leaves().await;
    run.settle_quiet().await;
    assert_eq!(started(&run).len(), before, "no turn started");
    assert!(run.stored("[digest]").await.is_empty(), "nothing stored");
    assert!(run.daemon_log().contains("held farewell digest"));
}

#[tokio::test]
async fn dtc7_a_held_farewell_digest_rides_in_the_next_turn_with_its_weight() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    run.child_works_then_leaves().await;
    run.settle_quiet().await;
    run.user
        .request(
            "message.send",
            json!({"to":run.door,"kind":"note","body":"next"}),
        )
        .await
        .unwrap();
    wait(|| {
        rupd_turns(&run)
            .iter()
            .any(|turn| turn.iter().any(|e| e.contains("[digest]") && e.contains("review")))
    })
    .await;
}

#[tokio::test]
async fn dtc7_with_the_setting_off_a_working_farewell_digest_is_classified_as_before() {
    let run = Run::start_live_holding(false).await;
    run.let_settled_pass().await;
    let before = started(&run).len();
    run.child_works_then_leaves().await;
    assert!(run.farewell_wakes(before).await, "no turn within 2 s");
    assert!(!run.daemon_log().contains("held farewell digest"));
}

#[tokio::test]
async fn dtc7_a_farewell_digest_naming_a_child_that_is_not_working_still_wakes() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    let before = started(&run).len();
    run.user
        .request("rail.move", json!({"id":run.child,"parent":null,"index":0}))
        .await
        .unwrap();
    assert!(run.farewell_wakes(before).await, "no turn within 2 s");
}

#[tokio::test]
async fn dtc7_error_and_needs_you_still_wake_at_once() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    let before = run.digests().await.len();
    run.signal(&run.child, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&run.child, json!({"hook_event_name":"StopFailure"}))
        .await;
    tokio::time::timeout(Duration::from_secs(2), async {
        while run.digests().await.len() == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("an errored child wakes the Door within 2 s");
}

#[tokio::test]
async fn dtc7_a_wake_request_the_door_set_still_wakes_at_once() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    door_waits_on_child(&run).await;
    let before = started(&run).len();
    run.child_works_then_leaves().await;
    assert!(run.farewell_wakes(before).await, "no turn within 2 s");
    assert!(!run.daemon_log().contains("held farewell digest"));
}

#[tokio::test]
async fn dtc7_each_held_note_logs_its_hold_and_the_doors_next_act() {
    let run = Run::start_live_holding(true).await;
    run.let_settled_pass().await;
    run.child_works_then_leaves().await;
    run.settle_quiet().await;
    assert!(run.daemon_log().contains("held farewell digest"));
    run.user
        .request(
            "message.send",
            json!({"to":run.door,"kind":"note","body":"next"}),
        )
        .await
        .unwrap();
    wait(|| run.daemon_log().contains("released farewell digest")).await;
    let log = run.daemon_log();
    let line = log
        .lines()
        .find(|line| line.contains("released farewell digest"))
        .unwrap();
    assert!(line.contains(&format!("door={}", run.door)), "{line}");
    assert!(line.contains(&format!("child={}", run.child)), "{line}");
    assert!(line.contains("act=none"), "{line}");
}
