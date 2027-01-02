use super::*;
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

struct Clocked {
    now: Arc<AtomicI64>,
    adapter: ClaudeCode,
}

impl Clocked {
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(0));
        let clock = now.clone();
        let adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));
        Self { now, adapter }
    }

    fn at(&mut self, ms: i64, observation: Observation) -> Option<Kind> {
        self.now.store(ms, Ordering::SeqCst);
        self.adapter.observe(observation);
        self.adapter.status().map(|s| s.kind)
    }

    fn signal(&mut self, ms: i64, event: &str) -> Option<Kind> {
        self.at(ms, Observation::Signal(json!({ "hook_event_name": event })))
    }

    fn signal_tool(&mut self, ms: i64, event: &str, tool: &str) -> Option<Kind> {
        self.at(
            ms,
            Observation::Signal(json!({ "hook_event_name": event, "tool_use_id": tool })),
        )
    }

    fn title(&mut self, ms: i64, title: &str) -> Option<Kind> {
        self.at(ms, Observation::Title(title.into()))
    }
}

fn failure(a: &mut Clocked, ms: i64) -> Option<Status> {
    a.now.store(ms, Ordering::SeqCst);
    let payload = json!({"hook_event_name": "StopFailure", "error": "authentication_failed"});
    a.adapter.observe(Observation::Signal(payload)).changed
}

#[test]
fn u6909a_a_failure_with_no_prompted_turn_shows_nowhere() {
    let mut a = Clocked::new();
    a.signal(0, "SessionStart");
    a.title(100, "◐ Claude Code");
    a.title(300, "✳ Claude Code");
    assert_eq!(failure(&mut a, 400), None);
    assert_eq!(a.adapter.status().map(|s| s.kind), Some(Kind::Idle));
}

#[test]
fn u6909a_a_failure_that_ends_a_prompted_turn_still_shows() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    let status = failure(&mut a, 100).unwrap();
    assert_eq!(status.kind, Kind::Error);
    assert!(
        status.label.contains("could not sign in"),
        "{}",
        status.label
    );

    let mut b = Clocked::new();
    b.signal(0, "SessionStart");
    assert_eq!(failure(&mut b, 100), None);
    b.signal(200, "UserPromptSubmit");
    assert_eq!(failure(&mut b, 300).unwrap().kind, Kind::Error);
}

#[test]
fn u6909b_a_failure_that_ends_a_message_started_turn_shows() {
    let mut a = Clocked::new();
    a.signal(0, "Stop");
    assert_eq!(a.at(100, Observation::Delivered), Some(Kind::Working));
    a.title(200, "◐");
    a.title(5000, "✳");
    assert_eq!(failure(&mut a, 5100).unwrap().kind, Kind::Error);
    assert_eq!(failure(&mut a, 5200), None, "that turn has ended");

    assert_eq!(a.at(6000, Observation::Delivered), Some(Kind::Working));
    a.title(6100, "◐");
    assert_eq!(
        a.at(6100 + SPINNER_HOLD, Observation::Tick),
        Some(Kind::Working),
        "the turn that a retry started still runs"
    );
    assert_eq!(failure(&mut a, 20_000).unwrap().kind, Kind::Error);
}

#[test]
fn a2b_a_lone_spinner_after_stop_reads_idle() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    assert_eq!(a.signal(100, "Stop"), Some(Kind::Idle));
    assert_eq!(a.title(1500, "◐ task"), Some(Kind::Working));
    assert_eq!(a.adapter.tick_at(), Some(1500 + SPINNER_HOLD));
    assert_eq!(
        a.at(1500 + SPINNER_HOLD - 1, Observation::Tick),
        Some(Kind::Working)
    );
    assert_eq!(
        a.at(1500 + SPINNER_HOLD, Observation::Tick),
        Some(Kind::Idle)
    );
    assert_eq!(a.adapter.tick_at(), None);
}

#[test]
fn a2b_alternating_spinners_keep_working() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    a.signal(100, "Stop");
    let mut at = 1000;
    for glyph in ["◐", "◑", "◐", "◑", "◐"] {
        assert_eq!(a.title(at, glyph), Some(Kind::Working));
        assert_eq!(a.at(at + 960, Observation::Tick), Some(Kind::Working));
        at += 960;
    }
    assert_eq!(a.at(at + SPINNER_HOLD, Observation::Tick), Some(Kind::Idle));
}

#[test]
fn a2b_a_signal_drops_the_spinner_hold() {
    let mut a = Clocked::new();
    a.signal(0, "Stop");
    a.title(1000, "◐");
    assert!(a.adapter.tick_at().is_some());
    assert_eq!(a.signal(1100, "PostToolUse"), Some(Kind::Working));
    assert_eq!(a.adapter.tick_at(), Some(1100 + STALL_MS));
    assert_eq!(a.at(60_000, Observation::Tick), Some(Kind::Working));

    a.signal(61_000, "Stop");
    a.title(62_000, "◑");
    a.title(62_500, "✳");
    assert_eq!(a.adapter.tick_at(), None);
}

#[test]
fn dcl5_inactive_turn_stalls_but_live_background_work_does_not() {
    let mut a = Clocked::new();
    let ten = 10 * 60 * 1000;
    a.signal(0, "UserPromptSubmit");
    a.now.store(ten - 1, Ordering::SeqCst);
    assert!(
        !a.adapter.stalled(ten),
        "just under ten minutes is no stall"
    );
    a.now.store(ten, Ordering::SeqCst);
    assert!(a.adapter.stalled(ten));
    a.signal(ten, "PostToolUse");
    assert!(!a.adapter.stalled(ten), "activity clears the stall");
    a.signal(ten, "PreToolUse");
    a.now.store(4 * ten, Ordering::SeqCst);
    assert!(!a.adapter.stalled(ten));
    a.at(
        4 * ten,
        Observation::Signal(json!({"hook_event_name":"SubagentStart","agent_id":"b"})),
    );
    a.signal(4 * ten, "Stop");
    a.now.store(6 * ten, Ordering::SeqCst);
    assert!(!a.adapter.stalled(ten));
}

#[test]
fn dsg2_a_signal_restarts_the_ten_minute_window() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    assert_eq!(a.adapter.tick_at(), Some(STALL_MS));
    a.signal(STALL_MS - 1, "PostToolUse");
    assert_eq!(a.adapter.tick_at(), Some(2 * STALL_MS - 1));
    a.now.store(STALL_MS, Ordering::SeqCst);
    assert!(!a.adapter.stalled(STALL_MS));
    a.now.store(2 * STALL_MS - 1, Ordering::SeqCst);
    assert!(a.adapter.stalled(STALL_MS));
}

#[test]
fn dsg2_a_note_taken_then_quiet_gives_one_stalled_note_per_ten_minutes() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    assert_eq!(a.at(STALL_MS, Observation::Tick), Some(Kind::Working));
    assert_eq!(a.adapter.view().status.unwrap().label, STALLED);
    assert_eq!(a.adapter.tick_at(), None);
    a.at(STALL_MS + 60_000, Observation::Tick);
    assert_eq!(a.adapter.view().status.unwrap().label, STALLED);
    a.signal(STALL_MS + 61_000, "PostToolUse");
    assert_eq!(a.adapter.view().status.unwrap().label, "working");
    assert_eq!(a.adapter.tick_at(), Some(2 * STALL_MS + 61_000));
    a.at(2 * STALL_MS + 60_000, Observation::Tick);
    assert_eq!(a.adapter.view().status.unwrap().label, "working");
    assert_eq!(
        a.at(2 * STALL_MS + 61_000, Observation::Tick),
        Some(Kind::Working)
    );
    assert_eq!(a.adapter.view().status.unwrap().label, STALLED);
}

#[test]
fn dsg2_a_running_tool_call_is_not_a_stall() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    a.signal(1000, "PreToolUse");
    a.now.store(5 * STALL_MS, Ordering::SeqCst);
    assert!(!a.adapter.stalled(STALL_MS));
    assert_eq!(a.adapter.tick_at(), None);
    a.signal(5 * STALL_MS, "PostToolUse");
    assert_eq!(a.adapter.tick_at(), Some(6 * STALL_MS));
}

#[test]
fn dsg2_a_running_tool_call_is_not_a_stall_after_a_parallel_call_ends() {
    let mut a = Clocked::new();
    a.signal(0, "UserPromptSubmit");
    a.signal_tool(1000, "PreToolUse", "t1");
    a.signal_tool(2000, "PreToolUse", "t2");
    a.signal_tool(3000, "PostToolUse", "t1");
    a.now.store(5 * STALL_MS, Ordering::SeqCst);
    assert!(!a.adapter.stalled(STALL_MS));
    assert_eq!(a.adapter.tick_at(), None);
    a.signal_tool(5 * STALL_MS, "PostToolUse", "t2");
    assert_eq!(a.adapter.tick_at(), Some(6 * STALL_MS));
}

#[test]
fn b56_the_session_start_of_a_prompted_spawn_is_not_a_finish() {
    let mut a = Clocked::new();
    a.adapter = ClaudeCode::starting(|| 0);
    a.adapter.awaiting_prompt = true;
    assert_eq!(a.signal(0, "SessionStart"), Some(Kind::Working));
    assert_eq!(a.signal(10, "UserPromptSubmit"), Some(Kind::Working));
    assert_eq!(a.signal(20, "Stop"), Some(Kind::Idle));
    assert_eq!(a.adapter.view().finished, 1);
}

#[test]
fn u9571f_a_question_drawn_after_the_silent_lapse_is_needs_you_then_idle() {
    let mut a = Clocked::new();
    a.adapter = ClaudeCode::starting(|| 0);
    assert_eq!(a.at(1, Observation::Silent), Some(Kind::Idle));
    let question = [
        "Adding a new directory:",
        "/tmp/extra",
        "Is this a directory you created or one you trust?",
    ]
    .map(String::from)
    .to_vec();
    assert_eq!(a.at(2, Observation::Screen(question)), Some(Kind::NeedsYou));
    assert_eq!(a.at(3, Observation::Screen(vec![])), Some(Kind::NeedsYou));
    assert_eq!(
        a.at(4, Observation::Screen(vec!["│ ❯ │".into()])),
        Some(Kind::Idle)
    );
}

#[test]
fn u9571f_a_program_read_does_not_end_a_turn_opened_after_the_first_star() {
    for opened in [
        Observation::Title("◐ Claude Code".into()),
        Observation::Delivered,
    ] {
        let mut a = Clocked::new();
        a.adapter = ClaudeCode::starting(|| 0);
        assert_eq!(a.title(1, "✳"), Some(Kind::Idle));
        assert_eq!(a.at(2, opened), Some(Kind::Working));
        let status = Status {
            kind: Kind::Idle,
            label: "idle".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        };
        let read = Observation::Program {
            status,
            blocked: None,
        };
        assert_eq!(a.at(3, read), Some(Kind::Working));
    }
}

#[test]
fn a7180c_a_delivered_message_moves_the_agent_on_from_its_closing_question() {
    let mut a = Clocked::new();
    let stop =
        json!({"hook_event_name": "Stop", "last_assistant_message": "Which branch should I use?"});
    a.at(
        1,
        Observation::Signal(json!({"hook_event_name": "UserPromptSubmit"})),
    );
    assert_eq!(a.at(2, Observation::Signal(stop)), Some(Kind::NeedsYou));
    assert_eq!(a.at(3, Observation::Delivered), Some(Kind::Working));
    let ends = json!({"hook_event_name": "Stop"});
    assert_eq!(a.at(4, Observation::Signal(ends)), Some(Kind::Idle));
}

#[test]
fn sw11629b_a_tool_run_with_no_post_event_keeps_a_star_working_until_it_ends() {
    let mut a = Clocked::new();
    let tool = |a: &mut Clocked, ms: i64, event: &str| {
        a.at(
            ms,
            Observation::Signal(json!({"hook_event_name": event, "tool_use_id": "t1"})),
        )
    };
    a.signal(0, "UserPromptSubmit");
    tool(&mut a, 100, "PreToolUse");
    assert_eq!(a.title(200, "✳"), Some(Kind::Working));
    assert_eq!(
        a.at(200 + STAR_HOLD * 2, Observation::Tick),
        Some(Kind::Working)
    );
    tool(&mut a, 300 + STAR_HOLD * 2, "PostToolUse");
    assert_eq!(a.title(400 + STAR_HOLD * 2, "✳"), Some(Kind::Idle));
}

fn reattached(kind: Kind) -> Clocked {
    let mut a = Clocked::new();
    a.at(
        0,
        Observation::Restored(Status {
            kind,
            label: "restored".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        }),
    );
    a
}

#[test]
fn na11639a_a_repainted_star_does_not_end_the_turn_a_prompt_opened_after_the_reattach() {
    let mut a = reattached(Kind::Idle);
    a.signal(10, "UserPromptSubmit");
    assert_eq!(a.title(20, "✳ Ready"), Some(Kind::Working));
    a.title(30, "◐ Ready");
    assert_eq!(a.title(40, "✳ Ready"), Some(Kind::Idle));
}

#[test]
fn na11639a_a_repainted_star_with_no_signal_since_reads_idle() {
    let mut a = reattached(Kind::Working);
    assert_eq!(a.title(20, "✳ Ready"), Some(Kind::Idle));
}

fn hook(event: &str, helper: Option<&str>) -> Observation {
    Observation::Signal(
        json!({"hook_event_name": event, "tool_name": "Bash", "agent_id": helper,
        "last_assistant_message": "Should I ship it?"}),
    )
}

fn reopened(adapter: &ClaudeCode) -> ClaudeCode {
    let kept = serde_json::to_string(&adapter.retained().unwrap()).unwrap();
    let mut next = ClaudeCode::starting(|| 2000);
    next.observe(Observation::Resumed(serde_json::from_str(&kept).unwrap()));
    next.observe(Observation::Restored(adapter.status().unwrap().clone()));
    next
}

fn kind(adapter: &ClaudeCode) -> Kind {
    adapter.status().unwrap().kind
}

#[test]
fn u8030i_a_reopened_daemon_keeps_the_open_waits() {
    let mut before = ClaudeCode::new(|| 1000);
    before.observe(hook("UserPromptSubmit", None));
    before.observe(hook("PermissionRequest", None));
    before.observe(hook("PermissionRequest", Some("h1")));
    before.observe(Observation::Title("✳ work".into()));
    let mut after = reopened(&before);
    after.observe(hook("PreToolUse", Some("h2")));
    assert_eq!(kind(&after), Kind::NeedsYou, "another thread's tool");
    after.observe(Observation::Title("◐ work".into()));
    assert_eq!(kind(&after), Kind::Working, "the last answer");

    after.observe(hook("Stop", None));
    let mut after = reopened(&after);
    after.observe(hook("PreToolUse", Some("h2")));
    assert_eq!(kind(&after), Kind::NeedsYou, "a closing question");
}

#[test]
fn u8030i_a_file_without_waits_still_reopens() {
    let old = json!({"agents": ["h1"], "stopped": false, "turn_started": 5});
    let mut adapter = ClaudeCode::starting(|| 2000);
    adapter.observe(Observation::Resumed(serde_json::from_value(old).unwrap()));
    adapter.observe(hook("PreToolUse", None));
    assert_eq!(kind(&adapter), Kind::Working);
}

#[test]
fn a5482f_a_turn_whose_start_no_daemon_heard_ends_as_a_turn_of_its_own() {
    let mut a = Clocked::new();
    a.adapter.observe(Observation::Finished(1));
    a.adapter.observe(Observation::Restored(Status {
        kind: Kind::Idle,
        label: "idle".into(),
        since: 40,
        finished: "1".into(),
        waiting: None,
    }));
    a.now.store(100, Ordering::SeqCst);
    let stop = json!({
        "hook_event_name": "Stop",
        "prompt_id": "p2",
        "last_assistant_message": "The second part is ready.",
    });
    let view = a.adapter.observe(Observation::Signal(stop.clone())).view;
    let (turn, started, finished, text) = &*view.completed.unwrap();
    assert_eq!(
        (turn.as_str(), *started, *finished, text.as_str()),
        ("2", 40, 100, "The second part is ready.")
    );
    let again = a.adapter.observe(Observation::Signal(stop)).view;
    assert_eq!(again.finished, 2);
}
