use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::{ClaudeCode, STAR_HOLD};
use agents::{AgentAdapter, Observation};
use agents::{STALL_MS, STALLED};
use contracts::Kind;
use serde_json::json;

struct Turn {
    now: Arc<AtomicI64>,
    adapter: ClaudeCode,
    announced: Vec<Kind>,
    kind: Option<Kind>,
    label: String,
}

impl Turn {
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(0));
        let clock = Arc::clone(&now);
        let adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));
        Self {
            now,
            adapter,
            announced: Vec::new(),
            kind: None,
            label: String::new(),
        }
    }

    fn at(&mut self, ms: i64, observation: Observation) -> Kind {
        self.now.store(ms, Ordering::SeqCst);
        let folded = self.adapter.observe(observation);
        if let Some(status) = &folded.changed {
            self.label.clone_from(&status.label);
        }
        self.announced.extend(folded.changed.map(|s| s.kind));
        self.kind = self.announced.last().copied();
        self.kind.unwrap()
    }

    fn signal(&mut self, ms: i64, payload: serde_json::Value) -> Kind {
        self.at(ms, Observation::Signal(payload))
    }

    fn event(&mut self, ms: i64, event: &str) -> Kind {
        self.signal(ms, json!({ "hook_event_name": event }))
    }

    fn title(&mut self, ms: i64, title: &str) -> Kind {
        self.at(ms, Observation::Title(title.into()))
    }

    fn tick(&mut self, ms: i64) -> Kind {
        self.at(ms, Observation::Tick)
    }

    fn idle() -> Self {
        let mut turn = Self::new();
        turn.event(0, "SessionStart");
        turn.event(10, "UserPromptSubmit");
        assert_eq!(turn.event(20, "Stop"), Kind::Idle);
        turn.announced.clear();
        turn
    }

    fn woke(&self) -> usize {
        self.announced
            .iter()
            .filter(|kind| messages::wake::finished(**kind))
            .count()
    }
}

#[test]
fn ts1_a_turn_stays_working_from_prompt_to_its_stop() {
    let mut turn = Turn::idle();
    assert_eq!(turn.at(1_000, Observation::Delivered), Kind::Working);
    assert_eq!(turn.title(1_100, "◐ Claude Code"), Kind::Working);
    assert_eq!(turn.tick(9_000), Kind::Working);
    assert_eq!(turn.title(9_100, "✳ Claude Code"), Kind::Working);
    assert_eq!(turn.tick(20_000), Kind::Working);
    assert_eq!(turn.event(21_000, "PreCompact"), Kind::Working);
    assert_eq!(turn.title(22_000, "✳ Claude Code"), Kind::Working);
    assert_eq!(turn.event(60_000, "PostCompact"), Kind::Working);
    assert_eq!(turn.tick(70_000), Kind::Working);
    assert_eq!(turn.event(80_000, "Stop"), Kind::Idle);
}

#[test]
fn ts2_only_the_current_turns_stop_ends_it() {
    let mut turn = Turn::new();
    turn.event(0, "SessionStart");
    turn.announced.clear();
    let prompt = |id: &str| json!({"hook_event_name": "UserPromptSubmit", "prompt_id": id});
    let stop = |id: Option<&str>| match id {
        Some(id) => json!({"hook_event_name": "Stop", "prompt_id": id}),
        None => json!({"hook_event_name": "Stop"}),
    };
    turn.signal(10, prompt("first"));
    turn.signal(20, stop(Some("first")));
    turn.signal(30, prompt("second"));
    assert_eq!(turn.signal(40, stop(Some("first"))), Kind::Working);
    assert_eq!(turn.signal(50, stop(None)), Kind::Working);
    assert_eq!(turn.woke(), 1, "only the first turn's Stop finished");
    assert_eq!(turn.signal(60, stop(Some("second"))), Kind::Idle);
    assert_eq!(turn.woke(), 2);
}

#[test]
fn ts5_an_esc_in_the_terminal_ends_a_message_started_turn() {
    let mut turn = Turn::idle();
    turn.at(1_000, Observation::Delivered);
    turn.title(1_100, "✳ Claude Code");
    assert_eq!(turn.title(2_000, "◐ Claude Code"), Kind::Working);
    assert_eq!(turn.title(2_960, "◑ Claude Code"), Kind::Working);
    assert_eq!(turn.title(3_030, "✳ Claude Code"), Kind::Idle);
    assert_eq!(turn.woke(), 1, "one finish, one wake");

    let mut turn = Turn::idle();
    turn.at(1_000, Observation::Delivered);
    turn.title(1_100, "◐ Claude Code");
    turn.event(1_500, "PreToolUse");
    turn.title(2_000, "◑ Claude Code");
    assert_eq!(turn.title(2_070, "✳ Claude Code"), Kind::Working);
    assert_eq!(turn.tick(2_070 + STAR_HOLD), Kind::Idle);
    assert_eq!(turn.woke(), 1);
}

#[test]
fn ts4_no_wake_fires_while_a_compacting_turn_runs() {
    let mut turn = Turn::idle();
    turn.at(1_000, Observation::Delivered);
    turn.title(1_500, "◐ Claude Code");
    turn.event(2_000, "PreCompact");
    turn.title(2_500, "✳ Claude Code");
    turn.tick(10_000);
    turn.event(40_000, "PostCompact");
    turn.title(41_000, "✳ Claude Code");
    turn.tick(50_000);
    assert_eq!(turn.woke(), 0, "{:?}", turn.announced);
    assert!(!turn.announced.contains(&Kind::Idle));
    turn.event(60_000, "Stop");
    assert_eq!(turn.woke(), 1, "the wake fires once, at the Stop");
}

#[test]
fn ts6_an_unacknowledged_interrupt_does_not_skip_the_star_hold() {
    let mut turn = Turn::idle();
    turn.at(1_000, Observation::Delivered);
    turn.at(2_000, Observation::Interrupted);
    turn.event(3_000, "UserPromptSubmit");
    turn.event(3_500, "PreToolUse");
    assert_eq!(turn.title(4_000, "✳ Claude Code"), Kind::Working);
    assert_eq!(turn.tick(4_000 + STAR_HOLD), Kind::Idle);
}

#[test]
fn ts9_a_turn_quiet_for_the_stall_limit_is_stalled_until_the_next_activity() {
    let mut turn = Turn::idle();
    turn.event(1_000, "UserPromptSubmit");
    assert_eq!(
        turn.adapter.tick_at(),
        Some(1_000 + STALL_MS),
        "the stall is told by the clock"
    );
    assert_eq!(turn.tick(1_000 + STALL_MS - 1), Kind::Working);
    assert_ne!(turn.label, STALLED);
    assert_eq!(turn.tick(1_000 + STALL_MS), Kind::Working);
    assert_eq!(turn.label, STALLED);
    assert_eq!(turn.woke(), 0, "a stall finishes nothing");
    assert_eq!(
        turn.adapter.tick_at(),
        None,
        "a told stall asks for no second tick"
    );
    turn.event(2 * STALL_MS, "PostToolUse");
    assert_eq!(
        (turn.kind, turn.label.as_str()),
        (Some(Kind::Working), "working")
    );
    assert_eq!(turn.tick(3 * STALL_MS), Kind::Working);
    assert_eq!(turn.label, STALLED);
    assert_eq!(turn.event(3 * STALL_MS + 1, "Stop"), Kind::Idle);
    assert_eq!(turn.woke(), 1);

    let mut turn = Turn::idle();
    turn.event(1_000, "UserPromptSubmit");
    turn.event(1_100, "PreToolUse");
    assert_eq!(turn.adapter.tick_at(), None);
    assert_eq!(turn.tick(2 * STALL_MS), Kind::Working);
    assert_ne!(turn.label, STALLED);
}

#[test]
fn ts11_an_acknowledged_interrupt_makes_the_agent_idle_so_a_prompt_is_delivered() {
    for tool in [false, true] {
        let mut turn = Turn::idle();
        turn.at(1_000, Observation::Delivered);
        turn.title(1_100, "◐ Claude Code");
        if tool {
            turn.event(1_500, "PreToolUse");
        }
        turn.title(2_000, "◑ Claude Code");
        turn.title(6_000, "✳ Claude Code");
        assert_eq!(turn.kind, Some(Kind::Working));
        turn.at(7_000, Observation::Interrupted);
        assert_eq!(turn.tick(7_000), Kind::Idle);
        assert_eq!(turn.woke(), 1, "one finish");
        assert_eq!(turn.tick(90_000), Kind::Idle);
        assert_eq!(turn.woke(), 1);
    }
}

#[test]
fn ts12_a_running_first_turn_is_not_done_for_digest_or_prompt() {
    let mut turn = Turn::new();
    turn.event(0, "SessionStart");
    turn.event(10, "UserPromptSubmit");
    let woke = turn.woke();
    turn.title(20, "◐ Incubating");
    assert_eq!(turn.kind, Some(Kind::Working));

    turn.signal(
        30,
        json!({ "hook_event_name": "SessionEnd", "reason": "other" }),
    );
    turn.title(50, "◑ Incubating");

    assert_eq!(turn.kind, Some(Kind::Working));
    assert!(
        !turn.announced.contains(&Kind::Done),
        "{:?}",
        turn.announced
    );
    assert_eq!(turn.woke(), woke);

    assert_eq!(turn.event(70, "Stop"), Kind::Idle);
    assert_eq!(turn.event(80, "SessionEnd"), Kind::Done);
}
