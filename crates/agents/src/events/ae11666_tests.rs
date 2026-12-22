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
