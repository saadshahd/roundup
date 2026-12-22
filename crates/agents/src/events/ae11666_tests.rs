use crate::agent::Runs;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use contracts::Actor;
use serde_json::json;

use crate::Observation;
use crate::tests::*;

fn slow_owner_writes(shared: &crate::Shared) -> std::sync::mpsc::Receiver<()> {
    let (entered, started) = std::sync::mpsc::channel();
    let entered = Mutex::new(entered);
    *shared.events.later.owner_write.lock().unwrap() = Some(Arc::new(move || {
        let _ = entered.lock().unwrap().send(());
        thread::sleep(Duration::from_millis(500));
    }));
    started
}

fn idle_tree_time(shared: &crate::Shared) -> Duration {
    let started = Instant::now();
    shared.tree().unwrap();
    started.elapsed()
}

#[test]
fn ae11666a_agent_tree_answers_while_the_owner_file_is_written() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let idle = idle_tree_time(&shared);
    let entered = slow_owner_writes(&shared);
    let signalled = {
        let (shared, id) = (Arc::clone(&shared), id.clone());
        thread::spawn(move || {
            shared
                .observe(
                    Actor::daemon(),
                    &id,
                    "1",
                    Observation::Signal(
                        json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix the build"}),
                    ),
                )
                .unwrap();
        })
    };
    entered
        .recv_timeout(Duration::from_secs(5))
        .expect("the effect never started");

    let answered = idle_tree_time(&shared);

    assert!(
        answered < Duration::from_millis(50),
        "agent.tree took {answered:?} (idle {idle:?}) while the owner file was written"
    );
    signalled.join().unwrap();
}

fn hook(name: usize) -> serde_json::Value {
    match name {
        0 => json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix the build"}),
        1 => json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {}}),
        2 => json!({"hook_event_name": "Notification", "message": "needs input"}),
        _ => json!({"hook_event_name": "Stop"}),
    }
}

fn settled(order: &[usize]) -> (Option<contracts::Kind>, Option<contracts::Kind>) {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    for name in order {
        shared
            .observe(Actor::daemon(), &id, "1", Observation::Signal(hook(*name)))
            .unwrap();
    }
    let in_lock = match shared.runs().slot(&id) {
        Some(crate::Slot::Running(run)) => run.view().status.as_ref().map(|s| s.kind),
        _ => None,
    };
    let rail = shared
        .tree()
        .unwrap()
        .into_iter()
        .find(|node| node.base.id == id)
        .and_then(|node| node.status().map(|s| s.kind));
    (in_lock, rail)
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 24, ..Default::default() })]
    #[test]
    fn ae11666d_effect_order_survives_any_command_order(
        order in proptest::collection::vec(0usize..4, 1..8)
    ) {
        let (in_lock, rail) = settled(&order);
        proptest::prop_assert_eq!(in_lock, rail);
        proptest::prop_assert_eq!(settled(&order), (in_lock, rail));
    }
}
