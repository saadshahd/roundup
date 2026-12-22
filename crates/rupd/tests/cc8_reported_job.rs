#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{Served, advance};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use serde_json::json;

const BOUND: Duration = Duration::from_secs(10);

const CLAUDE: &str = "if [ \"$1\" = -p ]; then exit 1; fi\ncat >> \"$(dirname \"$0\")/asked\"\n";

struct Run {
    served: Served,
    now: Arc<AtomicI64>,
    dir: tempfile::TempDir,
    job: String,
    attempt: String,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let now = Arc::new(AtomicI64::new(1));
        let clock = Arc::clone(&now);
        let served = Served::start(project, CLAUDE, move || clock.load(Ordering::SeqCst)).await;
        let door = served.workstream("Ship").await;
        let node = served
            .as_agent(&door)
            .await
            .request(
                "agent.spawn",
                json!({"name":"sweep","parent":door,"cwd":project,"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        Self {
            served,
            now,
            dir,
            job: node["id"].as_str().unwrap().to_owned(),
            attempt: node["attempt"].as_str().unwrap().to_owned(),
        }
    }

    async fn stop_over_threshold(&self) {
        self.served
            .signal(
                &self.job,
                json!({"hook_event_name":"Stop","usage":{"input_tokens":125000}}),
            )
            .await;
    }

    fn report(&self) {
        rupd::test_support::record_report(&self.served.daemon, &self.job, &self.attempt);
    }

    async fn agents_other_than_job(&self) -> usize {
        self.served
            .tree()
            .await
            .iter()
            .filter(|n| n["kind"] == "agent" && n["id"] != self.job.as_str())
            .count()
    }

    async fn job_on_rail(&self) -> bool {
        self.served.node(&self.job).await.is_some()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cc8_a_job_that_reported_gets_no_fresh_agent_over_the_threshold() {
    let run = Run::start().await;
    run.report();
    run.stop_over_threshold().await;
    run.served.write_note(&run.job).await;
    advance(&run.now, 10_000).await;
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
    run.served.write_note(&run.job).await;
    advance(&run.now, 10_000).await;
    assert!(run.job_on_rail().await);
    assert_eq!(run.agents_other_than_job().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn cc8_a_job_that_stopped_before_reporting_still_gets_one_fresh_agent() {
    let run = Run::start().await;
    run.stop_over_threshold().await;
    run.served.write_note(&run.job).await;
    advance(&run.now, 10_000).await;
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

async fn wait_until_job_stopped(run: &Run) {
    tokio::time::timeout(BOUND, async {
        loop {
            let stopped = run
                .served
                .node(&run.job)
                .await
                .is_some_and(|job| job["terminal_id"].is_null());
            if stopped {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the hand-off stops the Job");
}

#[tokio::test(flavor = "multi_thread")]
async fn cc9_a_report_between_the_stop_and_the_start_starts_no_fresh_agent() {
    let run = Run::start().await;
    run.stop_over_threshold().await;
    run.served.write_note(&run.job).await;
    run.served.lose_note(&run.job).await;
    wait_until_job_stopped(&run).await;
    run.report();
    run.served.write_note(&run.job).await;
    advance(&run.now, 70_000).await;
    assert_eq!(run.agents_other_than_job().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn cc9_a_report_that_never_lands_still_gets_one_fresh_agent() {
    let run = Run::start().await;
    run.stop_over_threshold().await;
    run.served.write_note(&run.job).await;
    wait_until_job_stopped(&run).await;
    advance(&run.now, 10_000).await;
    tokio::time::timeout(BOUND, async {
        while run.agents_other_than_job().await == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("a fresh Agent takes the Job's place");
    assert_eq!(run.agents_other_than_job().await, 1);
}
