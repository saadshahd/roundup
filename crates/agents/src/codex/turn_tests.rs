use contracts::{Kind, Status};
use serde_json::{Value, json};

use super::launch::hook_hash;
use super::starting;
use crate::{AgentAdapter, Folded, Observation};

type Codex = Box<dyn AgentAdapter + Send>;

fn recorded(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("recorded/turns.json")).unwrap();
    crate::codex::cut(&all[name])
}

fn hook(codex: &mut Codex, payload: Value) -> Folded {
    codex.observe(Observation::Signal(payload))
}

fn prompt() -> Value {
    json!({"hook_event_name": "UserPromptSubmit", "turn_id": "t", "prompt": "go"})
}

fn stop(message: &str) -> Value {
    crate::codex::cut(&json!({
        "hook_event_name": "Stop", "turn_id": "t", "stop_hook_active": false,
        "last_assistant_message": message,
    }))
}

fn report(codex: &mut Codex, kind: Kind) -> Folded {
    let status = Status {
        kind,
        label: format!("{kind:?}").to_lowercase(),
        since: 0,
        finished: "0".into(),
        waiting: None,
    };
    codex.observe(Observation::Program {
        status,
        blocked: None,
    })
}

fn working() -> Codex {
    let (mut codex, _) = starting(|| 1);
    hook(&mut codex, prompt());
    report(&mut codex, Kind::Working);
    codex
}

fn shown(folded: &Folded) -> (Kind, &str) {
    let status = folded.view.status.as_ref().unwrap();
    (status.kind, &status.label)
}

fn plan_screen() -> Vec<String> {
    [
        "• Proposed Plan",
        "  - Rename the timer",
        "",
        "  Implement this plan?",
        "",
        "› 1. Yes, implement this plan          Switch to Default and start coding.",
        "  2. Yes, clear context and implement  Fresh thread.",
        "  3. No, stay in Plan mode             Continue planning with the model.",
        "",
        "  enter select · esc back",
    ]
    .map(str::to_owned)
    .to_vec()
}

const CLOSING: &str = "I renamed it.\n\nWhich name should the old file get?";
const ASKS: (Kind, &str) = (Kind::NeedsYou, "asks: Which name should the old file get?");

#[test]
fn ca10_a_closing_question_is_needs_you_until_the_next_prompt() {
    let mut codex = working();
    assert_eq!(shown(&hook(&mut codex, stop(CLOSING))).0, Kind::Working);
    let asked = report(&mut codex, Kind::Done);
    assert_eq!(shown(&asked), ASKS);
    let waiting = asked.view.status.unwrap().waiting.unwrap();
    assert!(waiting.stop);
    assert_eq!(shown(&report(&mut codex, Kind::Idle)), ASKS);
    assert_ne!(shown(&hook(&mut codex, prompt())).0, Kind::NeedsYou);
    report(&mut codex, Kind::Working);
    hook(&mut codex, stop("Done."));
    assert_eq!(shown(&report(&mut codex, Kind::Done)), (Kind::Done, "done"));
}

#[test]
fn ca10_a_closing_report_or_an_unsure_message_stays_done() {
    for message in [
        "All tests pass and the timer is renamed.",
        &crate::closing::tests::unsure("the name"),
        "",
    ] {
        let mut codex = working();
        hook(&mut codex, stop(message));
        let done = report(&mut codex, Kind::Done);
        assert_eq!(shown(&done), (Kind::Done, "done"), "{message}");
        assert!(done.view.unclear.is_none());
    }
}

#[test]
fn ca10_a_turn_that_goes_on_after_its_stop_asks_nothing() {
    let mut codex = working();
    hook(&mut codex, stop(CLOSING));
    hook(
        &mut codex,
        json!({"hook_event_name": "PreToolUse", "turn_id": "t", "tool_name": "Bash"}),
    );
    assert_eq!(shown(&report(&mut codex, Kind::Idle)), (Kind::Idle, "idle"));
}

#[test]
fn ca11_an_open_question_is_needs_you_until_a_prompt() {
    let asks = (Kind::NeedsYou, "Which name should I use?");
    let mut codex = working();
    assert_eq!(
        shown(&hook(&mut codex, recorded("question_called"))).0,
        Kind::Working
    );
    let asked = hook(&mut codex, recorded("question_accepted"));
    assert_eq!(shown(&asked), asks);
    assert!(!asked.view.status.unwrap().waiting.unwrap().stop);
    hook(&mut codex, stop("I went on with the rest."));
    for kind in [Kind::Working, Kind::Done, Kind::Idle] {
        assert_eq!(shown(&report(&mut codex, kind)), asks);
    }
    assert_eq!(shown(&report(&mut codex, Kind::Error)).0, Kind::Error);
    report(&mut codex, Kind::Working);
    let answered = hook(&mut codex, prompt());
    assert_eq!(shown(&answered), (Kind::Working, "working"));
}

#[test]
fn ca11_a_question_without_words_is_readable() {
    let mut question = recorded("question_accepted");
    question["tool_input"]["questions"][0]["title"] = "**".into();
    let mut codex = working();
    assert_eq!(
        shown(&hook(&mut codex, question)),
        (Kind::NeedsYou, "asks a question")
    );
}

#[test]
fn ca11_an_interrupted_turn_ends_its_question() {
    let mut codex = working();
    hook(&mut codex, recorded("question_accepted"));
    assert_eq!(shown(&report(&mut codex, Kind::Idle)), (Kind::Idle, "idle"));
}

#[test]
fn ca12_an_open_subagent_holds_working_until_it_stops() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    hook(&mut codex, recorded("agent_tool"));
    hook(&mut codex, stop("A subagent is on it."));
    let held = report(&mut codex, Kind::Done);
    assert_eq!(
        shown(&held),
        (Kind::Working, "waiting on 1 background Agent")
    );
    assert_eq!(held.view.waits.len(), 1);
    assert_eq!(held.view.finished, 0);
    let ended = hook(&mut codex, recorded("agent_stopped"));
    assert_eq!(shown(&ended), (Kind::Done, "done"));
    assert!(ended.view.waits.is_empty());
    assert_eq!(ended.view.finished, 1);
}

#[test]
fn ca12_a_follow_up_task_opens_its_subagent_again() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    hook(&mut codex, recorded("agent_stopped"));
    assert_eq!(shown(&report(&mut codex, Kind::Done)).0, Kind::Done);
    assert_eq!(
        shown(&hook(&mut codex, recorded("agent_tool"))).0,
        Kind::Working
    );
    assert_eq!(
        shown(&hook(&mut codex, recorded("agent_stopped"))).0,
        Kind::Done
    );
}

#[test]
fn ca12_a_closing_question_shows_over_an_open_subagent() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    hook(&mut codex, stop(CLOSING));
    assert_eq!(shown(&report(&mut codex, Kind::Done)), ASKS);
    assert_eq!(shown(&hook(&mut codex, recorded("agent_stopped"))), ASKS);
}

#[test]
fn ca12_a_rollout_whose_turn_is_over_closes_its_subagent() {
    let dir = tempfile::tempdir().unwrap();
    let agent = crate::program_turn::OpenAgent {
        id: "a".into(),
        turn: "t2".into(),
        log: dir.path().join("rollout.jsonl"),
    };
    let event = |kind: &str, turn: &str| {
        json!({"type": "event_msg", "payload": {"type": kind, "turn_id": turn}}).to_string()
    };
    let over = |events: &[String]| {
        std::fs::write(&agent.log, events.join("\n")).unwrap();
        crate::codex::over(&agent)
    };
    let before = event("task_complete", "t1");
    let started = event("task_started", "t2");
    assert!(!crate::codex::over(&agent));
    assert!(!over(std::slice::from_ref(&before)));
    assert!(!over(&[before.clone(), started.clone()]));
    for end in ["task_complete", "turn_aborted"] {
        let ended = event(end, "t2");
        assert!(over(&[before.clone(), started.clone(), ended.clone()]));
        assert!(!over(&[
            started.clone(),
            ended,
            event("task_started", "t3")
        ]));
    }
}

#[test]
fn ca13_the_plan_dialog_is_needs_you_while_it_is_on_the_screen() {
    let asks = (Kind::NeedsYou, "Implement this plan?");
    let mut codex = working();
    hook(&mut codex, recorded("plan_stop"));
    report(&mut codex, Kind::Done);
    let asked = codex.observe(Observation::Screen(plan_screen()));
    assert_eq!(shown(&asked), asks);
    assert!(asked.view.reads_screen);
    assert_eq!(shown(&report(&mut codex, Kind::Idle)), asks);
    let gone = codex.observe(Observation::Screen(vec!["› Ask Codex to do".into()]));
    assert_eq!(shown(&gone), (Kind::Idle, "idle"));
    codex.observe(Observation::Screen(plan_screen()));
    let approved = report(&mut codex, Kind::Working);
    assert_eq!(shown(&approved), (Kind::Working, "working"));
    assert!(!approved.view.reads_screen);
}

#[test]
fn ca13_a_message_about_the_dialog_is_not_the_dialog() {
    let mut quoted = plan_screen();
    quoted.extend((0..12).map(|line| format!("line {line}")));
    for screen in [
        quoted,
        vec![
            "• Codex asks \"Implement this plan?\" next.".to_owned(),
            "  1. Yes, implement this plan".to_owned(),
        ],
    ] {
        let mut codex = working();
        report(&mut codex, Kind::Done);
        let read = codex.observe(Observation::Screen(screen));
        assert_eq!(shown(&read).0, Kind::Done);
    }
}

#[test]
fn ca13_the_screen_is_read_only_after_a_turn() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let (mut codex, view) = starting(move || clock.load(Ordering::SeqCst));
    assert!(!view.reads_screen);
    report(&mut codex, Kind::Working);
    let ended = report(&mut codex, Kind::Done).view;
    assert!(ended.reads_screen);
    now.store(ended.next_due.unwrap(), Ordering::SeqCst);
    let later = codex.observe(Observation::Tick).view;
    assert!(!later.reads_screen && later.next_due.is_none());
    assert!(!report(&mut codex, Kind::Idle).view.reads_screen);
}

fn reopened(saved: Status) -> Codex {
    let (mut codex, _) = starting(|| 1);
    codex.observe(Observation::Restored(saved));
    codex
}

#[test]
fn ca14_a_reopen_holds_a_saved_ask() {
    let closing = {
        let mut codex = working();
        hook(&mut codex, stop(CLOSING));
        report(&mut codex, Kind::Done)
    };
    let question = hook(&mut working(), recorded("question_accepted"));
    for asked in [closing, question] {
        let mut codex = reopened(asked.view.status.clone().unwrap());
        assert_eq!(shown(&report(&mut codex, Kind::Idle)), shown(&asked));
        assert_ne!(shown(&hook(&mut codex, prompt())).0, Kind::NeedsYou);
    }
    let mut codex = working();
    report(&mut codex, Kind::Done);
    let plan = codex.observe(Observation::Screen(plan_screen()));
    let mut codex = reopened(plan.view.status.unwrap());
    assert_eq!(shown(&report(&mut codex, Kind::Idle)).0, Kind::NeedsYou);
    let gone = codex.observe(Observation::Screen(Vec::new()));
    assert_eq!(shown(&gone).0, Kind::Idle);
}

#[test]
fn ca14_a_reopen_lets_a_saved_wait_go() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    let held = report(&mut codex, Kind::Done).view.status.unwrap();
    let mut codex = reopened(held.clone());
    let tool = hook(&mut codex, recorded("agent_tool"));
    assert_eq!(shown(&tool).0, Kind::Working);
    let mut codex = reopened(held);
    let stopped = hook(&mut codex, recorded("agent_stopped"));
    assert_eq!(shown(&stopped).0, Kind::Done);
}

#[test]
fn ca14_an_end_lists_no_subagent() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    report(&mut codex, Kind::Done);
    let ended = codex.observe(Observation::Exit { code: Some(0) });
    assert_eq!(shown(&ended), (Kind::Idle, "stopped"));
    assert!(ended.view.waits.is_empty() && ended.view.open_agents.is_empty());
}

#[test]
fn ca14_the_launch_hooks_and_trusts_the_subagent_events() {
    let argv = super::stop_tests::launch_argv();
    let find = |start: &str| argv.iter().find(|arg| arg.starts_with(start)).unwrap();
    let trust = find("hooks.state=");
    for (event, key) in [
        ("SubagentStart", "subagent_start"),
        ("SubagentStop", "subagent_stop"),
    ] {
        let hook = find(&format!("hooks.{event}="));
        let (_, rest) = hook.split_once("command=").unwrap();
        let (command, _) = rest.split_once(",timeout").unwrap();
        assert!(command.contains(" signal "));
        assert!(trust.contains(&format!(
            "\"/<session-flags>/config.toml:{key}:0:0\"={{trusted_hash=\"{}\"}}",
            hook_hash(key, command)
        )));
    }
}
