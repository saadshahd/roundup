use std::sync::Arc;
use std::time::Duration;

use contracts::EventData;
use serde_json::json;

use crate::a8473e::end_of;
use crate::common::Fixture;
use crate::resume::door::{exited_door, start_door};
use crate::resume::holder::{job_naming, outside_holder, settings_of};
use crate::resume::{CONVERSATION, exited_with_conversation};

#[tokio::test]
async fn a8473g_a_resume_reattaches_the_live_run() {
    let f = Fixture::running("sleep 30");
    let door = exited_door(&f).await;
    let f = Arc::new(f);
    let old = door.attempt().unwrap();
    let starting = {
        let (f, id) = (Arc::clone(&f), door.id.clone());
        tokio::spawn(async move { start_door(&f, &id).await })
    };
    f.until_attempt_changed(&door.id, &old).await;
    f.session_start(&door.id, CONVERSATION, "resume")
        .await
        .unwrap();
    let live = starting.await.unwrap().unwrap();

    let held = f.terminals.list().await.len();
    let again = start_door(&f, &door.id).await.unwrap();

    assert_eq!(again.terminal_id(), live.terminal_id());
    assert_eq!(again.attempt(), live.attempt());
    assert_eq!(f.terminals.list().await.len(), held);
}

#[tokio::test]
async fn a8473g_an_outside_holder_is_named_with_its_pid() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let settings = settings_of(&f, &node.id);
    job_naming(&f, &settings);
    let mut holder = outside_holder(&settings, "trap '' TERM");
    let pid = holder.id().unwrap();
    let mut events = f.bus.subscribe();
    let f = Arc::new(f);
    let old = node.attempt().unwrap();
    let resuming = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &old).await;
    tokio::time::pause();

    let err = resuming.await.unwrap().unwrap_err();
    holder.kill().await.unwrap();

    let label = loop {
        match events.try_recv() {
            Ok(event) => match event.data {
                EventData::AgentStatus(status) if status.ended && status.end.is_some() => {
                    break status.status.label;
                }
                _ => {}
            },
            Err(cause) => panic!("no end record of the failed resume ({cause}): {err}"),
        }
    };
    assert!(
        label.contains(&format!("process {pid} (sh) outside roundup")),
        "{label}"
    );
}

async fn timed_out_retry(f: Fixture, id: &str) -> (Fixture, String) {
    let old = f.attempt(id).await;
    let f = Arc::new(f);
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.to_owned());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(id, &old).await;
    let terminal = loop {
        if let Some(terminal) = f.terminals.list().await.into_iter().find(|t| t.running) {
            break terminal.id;
        }
        tokio::task::yield_now().await;
    };
    let mut output = f.terminals.subscribe_output(&terminal).unwrap();
    if output.start() == 0 {
        tokio::time::timeout(Duration::from_secs(10), output.next())
            .await
            .expect("the retried program prints within 10 s");
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    resuming.await.unwrap().unwrap_err();
    let mut f = Arc::into_inner(f).unwrap();
    let (_, label) = end_of(&mut f, id).await;
    (f, label)
}

#[tokio::test]
async fn a8473g_a_repeating_retry_stops_and_shows_the_last_output() {
    let mut f = Fixture::running("echo claude-says-boom; sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    end_of(&mut f, &node.id).await;

    let (f, first) = timed_out_retry(f, &node.id).await;
    let (_, second) = timed_out_retry(f, &node.id).await;

    assert!(!first.contains("Retry stopped"), "{first}");
    assert!(
        second.contains("Retry stopped") && second.contains("claude-says-boom"),
        "{second}"
    );
}
