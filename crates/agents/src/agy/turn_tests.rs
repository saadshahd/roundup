use super::hook::{cut, read_stop, see};
use super::tests::{fold, kind, osc_observation, recorded, signal};
use crate::agent::fold::Facts;
use crate::{AgentAdapter, Observation, StopRead};
use contracts::Kind;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

type Shown = (Kind, String);

fn events(name: &str) -> Vec<Value> {
    let turns: Value = serde_json::from_str(include_str!("recorded/turns.json")).unwrap();
    turns[name].as_array().unwrap().clone()
}

fn with_last_line(mut hook: Value, last: &Value, dir: &Path) -> Value {
    let transcript = dir.join("transcript_full.jsonl");
    std::fs::write(
        &transcript,
        format!("{{\"type\":\"USER_INPUT\"}}\n{last}\n"),
    )
    .unwrap();
    hook["transcriptPath"] = json!(transcript);
    cut(&hook)
}

fn feed(adapter: &mut Box<dyn AgentAdapter + Send>, event: &Value, dir: &Path) -> Option<Shown> {
    let folded = match event["osc"].as_str() {
        Some(osc) => adapter.observe(osc_observation(osc)),
        None => signal(
            adapter,
            with_last_line(event["hook"].clone(), &event["last"], dir),
        ),
    };
    folded.changed.map(|status| (status.kind, status.label))
}

fn replayed(name: &str) -> Vec<Shown> {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = fold();
    events(name)
        .iter()
        .filter_map(|event| feed(&mut adapter, event, dir.path()))
        .collect()
}

fn working() -> Shown {
    (Kind::Working, "working".into())
}

fn idle() -> Shown {
    (Kind::Idle, "idle".into())
}

fn osc(state: &str) -> Observation {
    osc_observation(&format!("7501;state={state}:app=antigravity"))
}

fn closing(message: &str) -> Value {
    let last = json!({"source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "content": message});
    let hook = recorded("Stop");
    json!({"hook": hook, "last": last})
}

fn stopped_with(last: Value) -> Option<Shown> {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let event = json!({"hook": recorded("Stop"), "last": last});
    feed(&mut adapter, &event, dir.path())
}

#[test]
fn ay24_an_escape_typed_in_the_terminal_ends_the_turn() {
    assert_eq!(replayed("esc_typed"), [working(), idle()]);
}

#[test]
fn ay24_agys_own_working_report_starts_the_turn_and_its_first_idle_does_not_end_one() {
    let mut adapter = fold();
    assert!(adapter.observe(osc("idle")).changed.is_none());
    assert_eq!(kind(&adapter.observe(osc("working"))), Some(Kind::Working));
    assert!(adapter.observe(osc("done")).changed.is_none());
    let mut prompted = super::starting_prompted(|| 1).0;
    let startup = [
        "7501;state=blocked:kind=auth:app=antigravity:msg=U2lnbiBpbiByZXF1aXJlZA==",
        "7501;state=idle:app=antigravity",
    ];
    for report in startup {
        assert!(prompted.observe(osc_observation(report)).changed.is_none());
    }
}

#[test]
fn ay24_a_done_report_with_no_stop_ends_the_turn_and_a_late_stop_still_asks() {
    let done_while_working = || {
        let clock = Arc::new(AtomicI64::new(1));
        let now = clock.clone();
        let mut adapter = super::starting(move || now.load(Ordering::SeqCst)).0;
        adapter.observe(osc("working"));
        assert!(adapter.observe(osc("done")).changed.is_none());
        (adapter, clock)
    };
    let (mut adapter, clock) = done_while_working();
    clock.store(501, Ordering::SeqCst);
    assert_eq!(kind(&adapter.observe(Observation::Tick)), Some(Kind::Idle));

    let (mut adapter, clock) = done_while_working();
    let dir = tempfile::tempdir().unwrap();
    let asked = feed(
        &mut adapter,
        &closing("Should I push the branch?"),
        dir.path(),
    );
    assert_eq!(asked.map(|shown| shown.0), Some(Kind::NeedsYou));
    clock.store(501, Ordering::SeqCst);
    assert!(adapter.observe(Observation::Tick).changed.is_none());
}

#[test]
fn ay25_a_closing_question_is_needs_you_until_the_next_turn_and_is_not_read_twice() {
    let question = (
        Kind::NeedsYou,
        "asks: Tell me which of the two you want, timer or clock, and I will rename the module."
            .into(),
    );
    assert_eq!(
        replayed("closing_question"),
        [working(), question, working(), idle()]
    );
}

#[test]
fn ay25_a_closing_question_marks_its_record_as_a_stop() {
    let dir = tempfile::tempdir().unwrap();
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let event = closing(
        "I found two ways to fix the flaky test.\n\nA) retry the request  B) pin the clock\n\nWhich do you want?",
    );
    let payload = with_last_line(event["hook"].clone(), &event["last"], dir.path());
    let status = signal(&mut adapter, payload).changed.unwrap();
    assert_eq!(status.label, "asks: Which do you want?");
    let record = status.waiting.unwrap();
    assert!(record.stop && record.keys.is_none());
}

#[test]
fn ay25_only_the_final_message_of_the_turn_is_read() {
    let ask = "Should I push the branch?";
    let line = |more: Value| {
        let mut line = json!({"source": "MODEL", "type": "PLANNER_RESPONSE", "status": "DONE", "content": ask});
        line.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        line
    };
    assert_eq!(
        stopped_with(line(json!({}))).map(|shown| shown.0),
        Some(Kind::NeedsYou)
    );
    for other in [
        json!({"tool_calls": [{"name": "run_command"}]}),
        json!({"type": "USER_INPUT"}),
        json!({"content": "The branch is pushed."}),
    ] {
        assert_eq!(stopped_with(line(other)), Some(idle()));
    }
    assert_eq!(stopped_with(json!("not a step")), Some(idle()));
}

#[test]
fn ay27_a_question_asked_while_work_still_runs_waits_for_the_answer() {
    let question = |text: &str| (Kind::NeedsYou, format!("asks: {text}"));
    let dialog = (Kind::NeedsYou, "Approve subagent action".into());
    let deploy = question("Should I deploy it to staging when it passes?");
    assert_eq!(
        replayed("question_over_background"),
        [working(), deploy, working(), idle()]
    );
    let deploy = question("Should I deploy it to staging when it is done?");
    assert_eq!(
        replayed("question_over_subagent"),
        [working(), deploy.clone(), dialog, deploy, working(), idle()]
    );
}

#[test]
fn ay27_only_the_next_turn_takes_down_a_question_over_running_work() {
    let dir = tempfile::tempdir().unwrap();
    let run = events("question_over_background");
    let hook = |name: &str, over: bool| {
        run.iter()
            .find(|event| event["hook"]["hookEventName"] == name && event["last"].is_null() != over)
            .unwrap()
            .clone()
    };
    let mut adapter = fold();
    adapter.observe(osc("working"));
    let asked = feed(&mut adapter, &hook("Stop", true), dir.path());
    assert_eq!(asked.map(|shown| shown.0), Some(Kind::NeedsYou));
    assert!(feed(&mut adapter, &hook("PostToolUse", false), dir.path()).is_none());
    assert!(adapter.observe(osc("working")).changed.is_none());
    assert!(adapter.observe(Observation::Tick).changed.is_none());
    assert_eq!(
        feed(&mut adapter, &hook("PreInvocation", false), dir.path()),
        Some(working())
    );
    let mut told = hook("Stop", true);
    told["last"]["content"] = json!("The build is running.");
    assert!(feed(&mut adapter, &told, dir.path()).is_none());
}

#[test]
fn ay26_a_subagent_neither_ends_the_turn_nor_hides_the_open_dialog() {
    let dialog = (Kind::NeedsYou, "Approve subagent action".into());
    assert_eq!(
        replayed("subagents_ask"),
        [working(), dialog, working(), idle()]
    );
}

#[test]
fn ay26_a_subagents_hooks_name_no_conversation_prompt_or_hand_over() {
    let hooks: Vec<Value> = events("subagents_ask")
        .iter()
        .filter_map(|event| event.get("hook"))
        .map(cut)
        .filter(|hook| hook["conversationId"] != "ec0c9c1a-5b7e-4d3a-9f2e-1d6a7b8c9d01")
        .collect();
    assert!(hooks.iter().any(|hook| hook["hookEventName"] == "Stop"));
    for hook in hooks {
        let seen = see(&hook).unwrap();
        assert!(seen.conversation.is_none() && !seen.session_start);
        assert!(matches!(read_stop(&hook), StopRead::Off));
        let facts = Facts::of(&Observation::Signal(hook));
        assert!(!facts.prompt && !facts.user_submit);
    }
}
