use std::sync::Arc;
use std::time::Duration;

use contracts::Kind;
use contracts::agent::{RailNode, StatusEvent};
use contracts::extension::{AgentEvent, ToExtension};
use contracts::{Actor, EventData};

use super::super::idle_gate::open_work;
use crate::Daemon;
use crate::test_support::{ReplyState, reply_daemon_with};

struct World {
    daemon: Arc<Daemon>,
    state: Arc<ReplyState>,
    messages: Arc<messages::Messages>,
    _dir: tempfile::TempDir,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let clock: messages::Clock = Arc::new(|| 1_000_000);
    let (daemon, _watchers, state, _) =
        reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    let daemon = Arc::new(daemon);
    let messages = Arc::clone(daemon.sender.get().unwrap());
    daemon
        .extensions
        .heard_agents
        .lock()
        .insert("1".into(), "hum".into());
    tokio::spawn(super::super::todo_frame::hear_agents_end(
        daemon.bus.subscribe(),
        Arc::downgrade(&daemon),
    ));
    World {
        daemon,
        state,
        messages,
        _dir: dir,
    }
}

async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

impl World {
    async fn status(&self, id: &str, kind: Kind) {
        self.state.status(id, kind);
        settle().await;
    }

    fn wake(&self) {
        self.messages
            .save_wake("1", &["2".to_owned()], false, &[], 0, None)
            .unwrap();
    }

    fn idled(&self) -> bool {
        self.daemon.extensions.idled.lock().contains("1")
    }

    async fn after(&self, seconds: u64) {
        tokio::time::advance(Duration::from_secs(seconds)).await;
        settle().await;
    }
}

#[tokio::test(start_paused = true)]
async fn hu140_a_wake_taken_just_before_the_turn_ends_holds_idle() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.wake();
    w.status("1", Kind::Idle).await;
    w.after(60).await;
    assert!(!w.idled(), "the wake is read when the frame is about to go");
}

#[tokio::test(start_paused = true)]
async fn hu140_a_running_child_holds_idle() {
    let w = world();
    w.state.nodes.lock()[1].base.parent = Some("1".into());
    w.status("1", Kind::Working).await;
    w.status("1", Kind::Idle).await;
    w.after(60).await;
    assert!(!w.idled(), "child 2 still works");
    w.status("2", Kind::Idle).await;
    w.after(11).await;
    assert!(w.idled(), "the child's end alone releases the parent");
}

#[tokio::test(start_paused = true)]
async fn hu140_an_open_question_or_todo_blocker_holds_idle() {
    let ask = vec![("1".to_owned(), Some("2".to_owned()))];
    assert!(open_work("1", &[], &ask));
    assert!(!open_work("2", &[], &ask));
    let w = world();
    w.state.nodes.lock()[0]
        .door_mut()
        .unwrap()
        .waits
        .push(agents::waits::todo_blocker(5));
    w.status("1", Kind::Working).await;
    w.status("1", Kind::Idle).await;
    w.after(60).await;
    assert!(!w.idled(), "a Todo blocker holds");
}

#[tokio::test(start_paused = true)]
async fn hu140_idle_follows_ten_quiet_seconds_after_the_last_open_work() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.wake();
    w.status("1", Kind::Idle).await;
    w.messages.drop_wakes_of("1").unwrap();
    w.status("1", Kind::Idle).await;
    w.after(9).await;
    assert!(!w.idled(), "ten seconds are not up");
    w.after(2).await;
    assert!(w.idled());
}

#[tokio::test(start_paused = true)]
async fn hu140_a_new_turn_cancels_the_wait() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.wake();
    w.status("1", Kind::Idle).await;
    w.messages.drop_wakes_of("1").unwrap();
    w.status("1", Kind::Idle).await;
    w.after(5).await;
    w.status("1", Kind::Working).await;
    w.after(30).await;
    assert!(!w.idled(), "the turn began, so nothing is sent");
    w.status("1", Kind::Idle).await;
    assert!(w.idled(), "this end counts afresh and goes at once");
}

#[tokio::test(start_paused = true)]
async fn hu140_an_agent_that_was_not_waiting_gets_idle_at_once() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.status("1", Kind::Idle).await;
    assert!(w.idled());
}

#[tokio::test(start_paused = true)]
async fn hu140_ended_is_never_held_back() {
    let w = world();
    w.wake();
    w.state.nodes.lock()[1].base.parent = Some("1".into());
    let node: &RailNode = &w.state.nodes.lock()[0].clone();
    let mut status = node.status().cloned().unwrap();
    status.kind = Kind::Done;
    w.daemon.bus.emit(
        Actor::daemon(),
        EventData::AgentStatus(Box::new(StatusEvent {
            end: None,
            ended: true,
            id: "1".into(),
            attempt: node.attempt().unwrap(),
            status_revision: node.status_revision().unwrap().next().unwrap(),
            status,
        })),
    );
    settle().await;
    assert!(
        w.daemon
            .extensions
            .unheard
            .lock()
            .iter()
            .any(|(_, frame)| matches!(
                frame,
                ToExtension::Agent {
                    event: AgentEvent::Ended,
                    ..
                }
            ))
    );
}

async fn waiter_stalled() -> crate::dcl5_tests::Run {
    use crate::dcl5_tests::Run;
    let run = Run::start().await;
    tokio::spawn(super::super::todo_frame::hear_agents_end(
        run.daemon.bus.subscribe(),
        Arc::downgrade(&run.daemon),
    ));
    let waiter = run.spawn("waiter").await;
    let other = run.spawn("other").await;
    run.signal(&waiter, "UserPromptSubmit").await;
    run.signal(&other, "UserPromptSubmit").await;
    run.daemon
        .extensions
        .heard_agents
        .lock()
        .insert(waiter.clone(), "hum".into());
    run.daemon
        .sender
        .get()
        .unwrap()
        .save_wake(&waiter, std::slice::from_ref(&other), false, &[], 0, None)
        .unwrap();
    run.signal(&waiter, "Stop").await;
    settle().await;
    run.now
        .store(agents::STALL_MS + 1, std::sync::atomic::Ordering::SeqCst);
    tokio::time::pause();
    tokio::time::advance(Duration::from_millis(agents::STALL_MS as u64 + 1)).await;
    settle().await;
    tokio::time::resume();
    run
}

#[tokio::test]
async fn hu140_waiting_names_what_it_waits_on() {
    use contracts::extension::StallCause;
    let run = waiter_stalled().await;
    let host = &run.daemon.extensions;
    let waiter = host.heard_agents.lock().keys().next().cloned().unwrap();
    assert_eq!(host.stalled.lock().get(&waiter), Some(&StallCause::Waiting));
    let frame = host
        .unheard
        .lock()
        .iter()
        .find_map(|(_, frame)| match frame {
            ToExtension::Agent {
                event: AgentEvent::Stalled,
                waiting_on,
                ..
            } => Some(waiting_on.clone()),
            _ => None,
        })
        .expect("a stalled frame");
    assert_eq!(frame.len(), 1);
    run.daemon.stop_terminals().await.unwrap();
}

#[tokio::test]
async fn hu140_waiting_adds_no_door_note() {
    let run = waiter_stalled().await;
    let notes = crate::dcl5_tests::call(
        &run.daemon,
        "message.list",
        serde_json::json!({"to": run.door}),
    )
    .await;
    assert!(notes.as_array().unwrap().iter().all(|m| {
        !m["body"]
            .as_str()
            .unwrap_or("")
            .starts_with("[stalled] waiter")
    }),);
    run.daemon.stop_terminals().await.unwrap();
}

fn stalled_frames(w: &World) -> usize {
    w.daemon
        .extensions
        .unheard
        .lock()
        .iter()
        .filter(|(_, frame)| {
            matches!(
                frame,
                ToExtension::Agent {
                    event: AgentEvent::Stalled,
                    ..
                }
            )
        })
        .count()
}

#[tokio::test(start_paused = true)]
async fn hu140_an_agent_that_starts_late_sends_idle() {
    use contracts::extension::StallCause;
    let w = world();
    w.daemon
        .extensions
        .tell_stalled("1", StallCause::NeverStarted)
        .await;
    w.status("1", Kind::Idle).await;
    assert!(!w.idled(), "no idle in place of the stall");
    w.status("1", Kind::Working).await;
    w.status("1", Kind::Idle).await;
    assert!(w.idled());
}

#[tokio::test(start_paused = true)]
async fn hu140_a_signal_ends_the_stall_and_allows_the_next() {
    use contracts::extension::StallCause;
    let w = world();
    w.daemon
        .extensions
        .tell_stalled("1", StallCause::Quiet)
        .await;
    w.daemon
        .extensions
        .tell_stalled("1", StallCause::Quiet)
        .await;
    assert_eq!(stalled_frames(&w), 1, "once per stall");
    w.status("1", Kind::Working).await;
    w.daemon
        .extensions
        .tell_stalled("1", StallCause::Quiet)
        .await;
    assert_eq!(stalled_frames(&w), 2);
}

#[tokio::test(start_paused = true)]
async fn ay27_a_running_agent_that_turns_error_is_heard_idle_once_per_turn() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.status("1", Kind::Error).await;
    assert!(w.idled());
    w.status("1", Kind::Error).await;
    assert!(w.idled());
    w.status("1", Kind::Working).await;
    assert!(!w.idled(), "a new turn began");
    w.status("1", Kind::Error).await;
    assert!(w.idled(), "this turn's failure counts afresh");
}

#[tokio::test(start_paused = true)]
async fn ay25_an_agy_agents_stalled_label_sends_one_quiet_frame() {
    let w = world();
    w.status("1", Kind::Working).await;
    w.state.status_labelled("1", Kind::Working, agents::STALLED);
    settle().await;
    assert_eq!(stalled_frames(&w), 1);
    w.state.status_labelled("1", Kind::Working, agents::STALLED);
    settle().await;
    assert_eq!(stalled_frames(&w), 1, "once per stall");
}
