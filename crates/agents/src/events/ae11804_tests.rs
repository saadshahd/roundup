use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use contracts::Actor;
use contracts::decide::{Answer, Question};
use rpc::RpcError;
use serde_json::{Value, json};

use crate::claude_code::decide::{Point, Provider, Toggles};
use crate::events::Job;
use crate::lane::Lane;
use crate::tests::*;
use crate::{Observation, Shared};

struct Approves(Arc<AtomicUsize>);

#[async_trait::async_trait]
impl Provider for Approves {
    async fn answer(
        &self,
        _point: Point,
        _system: &str,
        _schema: &str,
        _input: &[u8],
        _bound: Duration,
    ) -> Result<Value, String> {
        Err("untyped".into())
    }

    async fn decide(
        &self,
        _point: Point,
        _state: String,
        _questions: Vec<Question>,
        _bound: Duration,
    ) -> Result<Vec<Answer>, String> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(vec![Answer::YesNo {
            id: "allow".into(),
            yes: 0.95,
            confidence: 0.95,
        }])
    }
}

fn cyclic(shared: Arc<Shared>) -> Arc<Shared> {
    let Ok(mut shared) = Arc::try_unwrap(shared) else {
        panic!("a second holder of Shared");
    };
    Arc::new_cyclic(|me| {
        shared.me = me.clone();
        shared
    })
}

fn advising(shared: &Shared) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let slot = shared.decide.clone();
    slot.bind(Arc::new(Approves(Arc::clone(&asked))));
    slot.publish(Toggles {
        permission_advice: true,
        ..Toggles::default()
    });
    asked
}

fn permission_request() -> Value {
    json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": {"command": "ls"}})
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ae11804b_failed_effect_drops_its_advice_entry() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let shared = cyclic(shared);
    let asked = advising(&shared);
    let id = running_agent(&shared, None);
    let payload = permission_request();
    let advice: Job = shared
        .advise_permission(&mut Vec::new(), &id, &payload)
        .unwrap();
    let failing: Job = Box::new(|_| Err(RpcError::internal("save_input_started failed")));
    shared.events.later.push(vec![failing, advice]);

    let run = Arc::clone(&shared);
    Lane::new(1).blocking(move || run.run_later()).await;

    assert!(shared.advice.lock().unwrap().is_empty());
    assert!(shared.permission_allowed(&id, &payload).await);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ae11804c_slow_toggles_do_not_stall_other_agents_effects() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let shared = cyclic(shared);
    advising(&shared);
    let slow = running_agent(&shared, None);
    let other = running_agent(&shared, None);
    let lane: &'static Lane = Box::leak(Box::new(Lane::new(3)));
    let (locked, locking) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let gate = {
        let slot = shared.decide.clone();
        tokio::spawn(lane.blocking(move || {
            let _guard = slot.hold_toggles();
            locked.send(()).unwrap();
            let _ = released.recv();
        }))
    };
    locking.recv().unwrap();

    let first = {
        let shared = Arc::clone(&shared);
        tokio::spawn(lane.blocking(move || {
            shared
                .observe(
                    Actor::daemon(),
                    &slow,
                    "1",
                    Observation::Signal(permission_request()),
                )
                .unwrap();
        }))
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let second = {
        let shared = Arc::clone(&shared);
        tokio::spawn(lane.blocking(move || {
            let started = Instant::now();
            shared
                .observe(
                    Actor::daemon(),
                    &other,
                    "1",
                    Observation::Signal(
                        json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix the build"}),
                    ),
                )
                .unwrap();
            started.elapsed()
        }))
    };
    let took = second.await.unwrap();
    release.send(()).unwrap();
    gate.await.unwrap();
    first.await.unwrap();

    assert!(took < Duration::from_millis(50), "effects took {took:?}");
}
