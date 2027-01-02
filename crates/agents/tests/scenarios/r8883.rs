use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rpc::RpcError;
use serde_json::{Value, json};

use crate::common::{Fixture, GATED, star, until_file, until_holds};
use crate::steer::{RECORD, read, signal, typed, until_typed};

async fn mode_with_failing_writes(
    writes: u32,
    error: impl Fn() -> RpcError + Send + Sync + 'static,
) -> (Fixture, String, Arc<AtomicU32>) {
    let tries = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&tries);
    let (f, id) = mode_with_writes(Fixture::running(GATED), move || {
        if seen.fetch_add(1, Ordering::SeqCst) < writes {
            Err(error())
        } else {
            Ok(())
        }
    })
    .await;
    (f, id, tries)
}

async fn mode_with_writes(
    mut f: Fixture,
    before: impl Fn() -> Result<(), RpcError> + Send + Sync + 'static,
) -> (Fixture, String) {
    f.agents = f
        .agents
        .with_order_pause(Duration::from_millis(10))
        .with_steer_effect(move |_| before());
    let attribution = json!({
        "project":"source","agent":"1","project_name":"Source","agent_name":"Builder"});
    let mode = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path(), "name": "Target", "prompt": "port the parser",
                "start_attribution": attribution}),
        )
        .await
        .unwrap();
    let id = mode["id"].as_str().unwrap().to_owned();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    until_holds("the gate opened", || typed(&f).exists()).await;
    signal(&f, &id, "SessionStart").await;
    signal(&f, &id, "Stop").await;
    (f, id)
}

async fn delivery(f: &Fixture, id: &str) -> Value {
    let read = f
        .call("agent.instructions", json!({"id": id}))
        .await
        .unwrap();
    read["deliveries"][0].clone()
}

async fn until_state(f: &Fixture, id: &str, state: &str) -> Value {
    let mut beat = tokio::time::interval(Duration::from_millis(10));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            beat.tick().await;
            let now = delivery(f, id).await;
            if now["state"] == state {
                return now;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the delivery never became {state}"))
}

#[tokio::test]
async fn r8883c_a_refused_steer_is_retried_then_reported() {
    let (f, id, tries) = mode_with_failing_writes(1, || RpcError::conflict("refused")).await;
    until_state(&f, &id, "prepared").await;
    until_typed(&f, "\x1b[200~port the parser\x1b[201~\r".len()).await;
    signal(&f, &id, "UserPromptSubmit").await;
    until_state(&f, &id, "submitted").await;
    assert_eq!(
        tries.load(Ordering::SeqCst),
        2,
        "one refused try, one that took"
    );
    assert_eq!(
        read(&typed(&f)).matches("port the parser").count(),
        1,
        "the session holds it once"
    );

    let (f, id, _) = mode_with_failing_writes(u32::MAX, || RpcError::conflict("refused")).await;
    let refused = until_state(&f, &id, "refused").await;
    assert!(
        refused["cause"]
            .as_str()
            .is_some_and(|c| c.contains("refused"))
    );
    assert!(f.agents.undelivered_prompts().contains_key(&id));
}

#[tokio::test]
async fn r8883a_a_write_that_may_have_landed_is_never_written_again() {
    let (f, id, tries) =
        mode_with_failing_writes(u32::MAX, || RpcError::unknown_outcome("may have landed")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(tries.load(Ordering::SeqCst), 1);
    assert_ne!(delivery(&f, &id).await["state"], "refused");
}

#[tokio::test]
async fn eo1f_an_order_is_not_typed_until_the_disk_holds_its_record() {
    let f = Fixture::running(GATED);
    let log = f.dir.path().join("agents.db-wal");
    let (f, id) = mode_with_writes(f, move || {
        let _ = std::fs::remove_file(&log);
        std::os::unix::fs::symlink(&log, &log).map_err(|err| RpcError::internal(err.to_string()))
    })
    .await;

    let mut beat = tokio::time::interval(Duration::from_millis(10));
    let refused = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            beat.tick().await;
            let read = f.call("agent.instructions", json!({"id": id})).await;
            if let Ok(read) = read
                && read["deliveries"][0]["state"] == "refused"
            {
                break read["deliveries"][0].clone();
            }
        }
    })
    .await
    .expect("the delivery is refused in time");

    assert!(
        refused["cause"]
            .as_str()
            .is_some_and(|cause| cause.contains("the disk refused the record"))
    );
    assert!(!read(&typed(&f)).contains("port the parser"));
}

#[tokio::test]
async fn r8883d_a_bound_whose_record_fails_is_recorded_once_it_can_be() {
    let mut f = Fixture::running(RECORD);
    f.agents = f
        .agents
        .with_order_pause(Duration::from_millis(10))
        .with_first_prompt_bound(Duration::from_millis(100));
    rusqlite::Connection::open(f.dir.path().join("agents.db"))
        .unwrap()
        .execute_batch(
            "CREATE TABLE refusals(at INTEGER);
         CREATE TRIGGER full BEFORE UPDATE OF state ON instruction_deliveries
         WHEN NEW.state='uncertain' AND (SELECT count(*) FROM refusals)=0
         BEGIN INSERT INTO refusals VALUES(1); SELECT RAISE(FAIL,'database or disk is full'); END;",
        )
        .unwrap();
    let id = f.spawn(None, Some("build it")).await.unwrap().base.id;
    until_state(&f, &id, "uncertain").await;
}

#[tokio::test]
async fn r8883e_a_workstream_prompt_nobody_took_fails_its_start() {
    let f = Arc::new(Fixture::running_without_inbox(RECORD));
    let id = f.workstream("team", None).await;
    let start = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move {
            f.call("rail.startDoor", json!({"id": id, "prompt": "build it"}))
                .await
        })
    };
    until_file(&f.dir.path().join("ready")).await;
    signal(&f, &id, "SessionStart").await;
    let error = start.await.unwrap().unwrap_err();
    assert_eq!(error.code, rpc::code::NOT_ACCEPTED);
}
