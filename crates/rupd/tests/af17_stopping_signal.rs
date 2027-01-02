use crate::{child_run, idle, rupd_harness};
use std::time::Duration;

use idle::idle;
use serde_json::{Value, json};

fn queue(run: &child_run::Run) -> std::path::PathBuf {
    let project = run.dir.path();
    rpc::spool::queue(&project.join("rupq"), &project.join("rupd.sock"))
}

fn spool(run: &child_run::Run, id: &str, params: Value) {
    let line = json!({"id": id, "method": "agent.signal", "params": params});
    rpc::spool::append(&queue(run), id, &line.to_string()).unwrap();
}

fn session_end(run: &child_run::Run) -> Value {
    json!({"id": run.child, "attempt": run.attempt, "payload": {"hook_event_name": "SessionEnd"}})
}

async fn drafts(run: &child_run::Run) -> Vec<Value> {
    run.user
        .request("feedback.drafts", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn reports_on(run: &child_run::Run) {
    run.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
}

async fn stopping(run: &child_run::Run) -> tokio::task::JoinHandle<()> {
    idle(run).await;
    tokio::time::timeout(child_run::BOUND, async {
        while !run.screen().await.contains("READY") {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the program sent its first hooks");
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    std::fs::write(run.dir.path().join("exit-delay"), "3").unwrap();
    let (user, child) = (run.user.clone(), run.child.clone());
    let stop = tokio::spawn(async move {
        user.request("agent.stop", json!({"id": child}))
            .await
            .unwrap();
    });
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            let refused = run
                .user
                .request("agent.signal", session_end(run))
                .await
                .err();
            if refused.is_some_and(|e| e.message.ends_with(" is stopping")) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the run is stopping");
    stop
}

async fn pending(run: &child_run::Run) -> usize {
    tokio::time::sleep(Duration::from_millis(600)).await;
    rpc::spool::pending(&queue(run)).unwrap().len()
}

#[tokio::test]
async fn af17_a_signal_refused_while_the_run_stops_records_no_call() {
    let run = child_run::Run::start().await;
    reports_on(&run).await;
    let stop = stopping(&run).await;
    spool(&run, &format!("{}:900", run.child), session_end(&run));
    assert_eq!(pending(&run).await, 1, "the drain keeps the line");
    assert!(drafts(&run).await.is_empty());
    stop.await.unwrap();
    assert!(drafts(&run).await.is_empty());
}

#[tokio::test]
async fn af17_other_signal_refusals_and_other_methods_still_record() {
    let run = child_run::Run::start().await;
    reports_on(&run).await;
    let stop = stopping(&run).await;
    spool(
        &run,
        &format!("{}:901", run.child),
        json!({"id": run.child}),
    );
    pending(&run).await;
    let drafted = drafts(&run).await;
    assert_eq!(drafted.len(), 1, "{drafted:?}");
    assert!(
        drafted[0]["text"]
            .as_str()
            .unwrap()
            .contains("agent.signal")
    );
    stop.await.unwrap();
}
