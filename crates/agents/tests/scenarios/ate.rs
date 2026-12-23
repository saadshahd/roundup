use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::common::Fixture;
use crate::resume::{CONVERSATION, exited_with_conversation};

fn resumed_script(resumed: &str) -> String {
    format!("case \"$*\" in *--resume*) {resumed};; *) sleep 30;; esac")
}

async fn resume_to_the_bound<F, Fut>(
    f: Fixture,
    conversation: &str,
    during: F,
) -> Result<(String, String), String>
where
    F: FnOnce(Arc<Fixture>, String, String) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let node = exited_with_conversation(&f, conversation).await;
    let old = node.attempt().unwrap().to_owned();
    tokio::time::pause();
    let f = Arc::new(f);
    let resuming = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &old).await;
    let attempt = f.attempt(&node.id).await;
    during(Arc::clone(&f), node.id.clone(), attempt).await;
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    let outcome = resuming.await.unwrap();
    let mut f = Arc::into_inner(f).unwrap();
    let outcome = match outcome {
        Ok(_) => return Err("resumed".into()),
        Err(err) => err.message,
    };
    crate::a8473e::end_of(&mut f, &node.id).await;
    let (_, label) = crate::a8473e::end_of(&mut f, &node.id).await;
    Ok((outcome, label))
}

#[tokio::test]
async fn ate1_a_timeout_names_the_runs_liveness_and_last_output() {
    let f = Fixture::running(&resumed_script("echo hello-from-the-new-run; sleep 30"));

    let (message, label) = resume_to_the_bound(f, CONVERSATION, |_, _, _| async {})
        .await
        .unwrap();

    for text in [&message, &label] {
        assert!(text.contains("still alive"), "{text}");
        assert!(text.contains("hello-from-the-new-run"), "{text}");
        assert!(text.contains("never arrived"), "{text}");
    }
}

#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn ate1_a_timeout_with_no_holder_does_not_blame_one() {
    let f = Fixture::running(&resumed_script("echo boom; sleep 1; exit 1"));

    let (message, _) = resume_to_the_bound(f, CONVERSATION, |f, _, _| async move {
        for _ in 0..500 {
            if !f.terminals.list().await.iter().any(|t| t.running) {
                return;
            }
            tokio::task::spawn_blocking(|| std::thread::park_timeout(Duration::from_millis(20)))
                .await
                .unwrap();
        }
        panic!("the fake run never exited");
    })
    .await
    .unwrap();

    assert!(message.contains("exited with code 1"), "{message}");
    assert!(message.contains("boom"), "{message}");
    assert!(!message.contains("may hold it"), "{message}");
}

struct Spooled(std::path::PathBuf, String);

impl Spooled {
    fn queue(id: &str, attempt: &str, payload: Value) -> Self {
        let queue = rpc::spool::queue(&rpc::spool::root().unwrap(), &rpc::socket_path().unwrap());
        let item = format!("{id}:{}", std::process::id());
        let line = json!({"id": item, "method": "agent.signal",
            "params": {"id": id, "attempt": attempt, "payload": payload}});
        rpc::spool::append(&queue, &item, &line.to_string()).unwrap();
        Self(queue, item)
    }
}

impl Drop for Spooled {
    fn drop(&mut self) {
        let _ = rpc::spool::remove(&self.0, &self.1);
    }
}

const SPOOLED_CONVERSATION: &str = "33333333-3333-3333-3333-333333333333";

const OTHER_SPOOLED_CONVERSATION: &str = "44444444-4444-4444-4444-444444444444";

fn start_payload(conversation: &str) -> Value {
    json!({"hook_event_name": "SessionStart", "session_id": conversation, "source": "resume"})
}

#[tokio::test]
async fn ate2_a_spooled_start_signal_acks_at_the_bound() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, SPOOLED_CONVERSATION).await;
    let old = node.attempt().unwrap().to_owned();
    let f = Arc::new(f);
    let resuming = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &old).await;
    let attempt = f.attempt(&node.id).await;
    let _spooled = Spooled::queue(&node.id, &attempt, start_payload(SPOOLED_CONVERSATION));

    let resumed = tokio::time::timeout(Duration::from_secs(30), resuming)
        .await
        .expect("the resume never ended")
        .unwrap();

    resumed.unwrap();
}

#[tokio::test]
async fn ate2_a_run_with_no_start_signal_in_any_store_times_out() {
    let f = Fixture::running("sleep 30");

    let held = std::sync::Mutex::new(None);
    let (message, _) = resume_to_the_bound(f, OTHER_SPOOLED_CONVERSATION, |_, id, attempt| {
        *held.lock().unwrap() = Some(Spooled::queue(
            &id,
            &format!("{attempt}9"),
            start_payload(OTHER_SPOOLED_CONVERSATION),
        ));
        async {}
    })
    .await
    .unwrap();

    assert!(message.contains("acknowledge failed"), "{message}");
}
