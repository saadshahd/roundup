use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use contracts::{Kind, Status};
use serde_json::{Value, json};

use super::command_over;
use super::launch::hook_hash;
use super::starting;
use crate::program_turn::{AgentTurn, Subagent};
use crate::{AgentAdapter, Folded, Observation, View};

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

fn completed(item: Value) -> String {
    json!({"type": "event_msg", "payload": {"type": "item_completed", "turn_id": "t", "item": item}})
        .to_string()
}

fn beside_rollout(mut payload: Value, item: Value) -> Value {
    let log = tempfile::NamedTempFile::new().unwrap();
    let after = json!({"type": "response_item", "payload": {"type": "message"}}).to_string();
    std::fs::write(log.path(), [completed(item), after].join("\n")).unwrap();
    payload["transcript_path"] = json!(log.path());
    crate::codex::cut(&payload)
}

fn follow_up() -> Value {
    let reached = json!({
        "type": "SubAgentActivity", "id": "call_1", "kind": "interacted",
        "agent_thread_id": recorded("agent_stopped")["agent_id"], "agent_path": "/root/one",
    });
    let called = json!({
        "hook_event_name": "PostToolUse", "turn_id": "t", "tool_use_id": "call_1",
        "tool_name": "collaborationfollowup_task", "tool_input": {"target": "one"},
    });
    beside_rollout(called, reached)
}

fn plan_stop() -> Value {
    let stop = json!({
        "hook_event_name": "Stop", "turn_id": "t", "stop_hook_active": false,
        "last_assistant_message": null,
    });
    beside_rollout(stop, json!({"type": "Plan", "text": "- Rename the timer"}))
}

fn title(codex: &mut Codex, title: &str) -> Folded {
    codex.observe(Observation::Title(title.to_owned()))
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
fn ca11_a_dismissed_question_ends_while_codex_works() {
    let mut codex = working();
    title(&mut codex, "⠋ Rename | roundup");
    hook(&mut codex, recorded("question_accepted"));
    let asked = title(&mut codex, "[ ! ] Action Required | Rename | roundup");
    assert_eq!(shown(&asked).0, Kind::NeedsYou);
    let dismissed = title(&mut codex, "⠙ Rename | roundup");
    assert_eq!(shown(&dismissed), (Kind::Working, "working"));
}

#[test]
fn ca11_a_question_outlives_its_turn() {
    for unanswered in [
        "[ ! ] Action Required | roundup",
        "[ ! ] Action Required | Rename | roundup",
    ] {
        let mut codex = working();
        hook(&mut codex, recorded("question_accepted"));
        title(&mut codex, unanswered);
        hook(&mut codex, stop("I went on with the rest."));
        report(&mut codex, Kind::Done);
        let named = unanswered.split_once(" | ").unwrap().1;
        assert_eq!(shown(&title(&mut codex, named)).0, Kind::NeedsYou);
    }
}

#[test]
fn ca11_a_new_conversation_ends_an_ask() {
    for ask in [recorded("question_accepted"), stop(CLOSING)] {
        let mut codex = working();
        hook(&mut codex, ask);
        title(&mut codex, "Rename | roundup");
        assert_eq!(shown(&report(&mut codex, Kind::Done)).0, Kind::NeedsYou);
        assert_eq!(shown(&title(&mut codex, "roundup")).0, Kind::Done);
    }
}

#[test]
fn ca12_an_open_subagent_holds_working_until_it_stops() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    hook(&mut codex, recorded("agent_tool"));
    hook(&mut codex, stop("A subagent is on it."));
    let reported = report(&mut codex, Kind::Done);
    assert_eq!(
        shown(&reported),
        (Kind::Working, "waiting on 1 background Agent")
    );
    assert_eq!(reported.view.waits.len(), 1);
    assert_eq!(reported.view.finished, 0);
    let ended = hook(&mut codex, recorded("agent_stopped"));
    assert_eq!(shown(&ended), (Kind::Done, "done"));
    assert!(ended.view.waits.is_empty());
    assert_eq!(ended.view.finished, 1);
}

#[test]
fn ca12_a_follow_up_task_opens_its_subagent_again() {
    for again in [follow_up(), recorded("agent_tool")] {
        let mut codex = working();
        hook(&mut codex, recorded("agent_started"));
        hook(&mut codex, recorded("agent_stopped"));
        hook(&mut codex, again);
        assert_eq!(shown(&report(&mut codex, Kind::Done)).0, Kind::Working);
        assert_eq!(
            shown(&hook(&mut codex, recorded("agent_stopped"))).0,
            Kind::Done
        );
    }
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
    let mut agent = Subagent {
        id: "a".into(),
        turn: AgentTurn::On("t2".into()),
        log: dir.path().join("rollout.jsonl"),
    };
    let event = |kind: &str, turn: &str| {
        json!({"type": "event_msg", "payload": {"type": kind, "turn_id": turn}}).to_string()
    };
    let ended = |agent: &Subagent, events: &[String]| {
        std::fs::write(&agent.log, events.join("\n")).unwrap();
        crate::codex::agent_over(agent).map(|stop| stop["turn_id"].as_str().unwrap().to_owned())
    };
    let before = event("task_complete", "t1");
    let started = event("task_started", "t2");
    assert!(crate::codex::agent_over(&agent).is_none());
    assert_eq!(ended(&agent, std::slice::from_ref(&before)), None);
    assert_eq!(ended(&agent, &[before.clone(), started.clone()]), None);
    for end in ["task_complete", "turn_aborted"] {
        let over = event(end, "t2");
        let events = [before.clone(), started.clone(), over.clone()];
        assert_eq!(ended(&agent, &events).as_deref(), Some("t2"));
        let next = event("task_started", "t3");
        assert_eq!(ended(&agent, &[started.clone(), over, next]), None);
    }
    agent.turn = AgentTurn::After("t1".into());
    assert_eq!(ended(&agent, std::slice::from_ref(&before)), None);
    let events = [before, started, event("task_complete", "t2")];
    assert_eq!(ended(&agent, &events).as_deref(), Some("t2"));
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
fn ca13_a_proposed_plan_is_needs_you_with_the_report() {
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let (mut codex, _) = starting(move || clock.load(Ordering::SeqCst));
    report(&mut codex, Kind::Working);
    assert_eq!(shown(&hook(&mut codex, plan_stop())).0, Kind::Working);
    let asked = report(&mut codex, Kind::Done);
    assert_eq!(shown(&asked), (Kind::NeedsYou, "Implement this plan?"));
    let undrawn = codex.observe(Observation::Screen(Vec::new()));
    assert_eq!(shown(&undrawn).0, Kind::NeedsYou);
    now.store(undrawn.view.next_due.unwrap(), Ordering::SeqCst);
    assert_eq!(shown(&codex.observe(Observation::Tick)).0, Kind::Done);
}

#[test]
fn ca13_a_turn_that_goes_on_after_its_plan_asks_nothing() {
    let mut codex = working();
    hook(&mut codex, plan_stop());
    hook(
        &mut codex,
        json!({"hook_event_name": "PreToolUse", "turn_id": "t", "tool_name": "Bash"}),
    );
    assert_eq!(shown(&report(&mut codex, Kind::Done)).0, Kind::Done);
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

fn reopened(view: &View) -> Codex {
    let (mut codex, _) = starting(|| 1);
    if let Some(kept) = &view.retained {
        let saved = serde_json::to_string(kept).unwrap();
        codex.observe(Observation::Resumed(serde_json::from_str(&saved).unwrap()));
    }
    codex.observe(Observation::Restored(view.status.clone().unwrap()));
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
        let mut codex = reopened(&asked.view);
        assert_eq!(shown(&report(&mut codex, Kind::Idle)), shown(&asked));
        assert_ne!(shown(&hook(&mut codex, prompt())).0, Kind::NeedsYou);
    }
    let mut codex = working();
    report(&mut codex, Kind::Done);
    let plan = codex.observe(Observation::Screen(plan_screen()));
    let mut codex = reopened(&plan.view);
    assert_eq!(shown(&report(&mut codex, Kind::Idle)).0, Kind::NeedsYou);
    let gone = codex.observe(Observation::Screen(Vec::new()));
    assert_eq!(shown(&gone).0, Kind::Idle);
}

#[test]
fn ca14_a_reopen_keeps_its_subagents() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    let reported = report(&mut codex, Kind::Done).view;
    let mut codex = reopened(&reported);
    let waiting = report(&mut codex, Kind::Done);
    assert_eq!(shown(&waiting).0, Kind::Working);
    assert_eq!(waiting.view.open_agents, reported.open_agents);
    let stopped = hook(&mut codex, recorded("agent_stopped"));
    assert_eq!(shown(&stopped).0, Kind::Done);
    let mut codex = reopened(&stopped.view);
    let resumed = hook(&mut codex, follow_up());
    assert_eq!(shown(&resumed).0, Kind::Working);
}

#[test]
fn ca14_an_end_lists_no_subagent() {
    let mut codex = working();
    hook(&mut codex, recorded("agent_started"));
    report(&mut codex, Kind::Done);
    let ended = codex.observe(Observation::Exit { code: Some(0) });
    assert_eq!(shown(&ended), (Kind::Idle, "stopped"));
    assert!(ended.view.waits.is_empty() && ended.view.retained.is_none());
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
            hook_hash(key, command, 5)
        )));
    }
}

const RUNS: (Kind, &str) = (Kind::Working, "waiting on a background command");

fn sessions(told: Value) -> String {
    let state = json!({"command_sessions": {"sessions": told}});
    json!({"type": "world_state", "payload": {"full": false, "state": state}}).to_string() + "\n"
}

fn running(id: &str) -> String {
    sessions(json!({id: {"session_id": 1, "status": "Running", "in_use": false}}))
}

fn command_ended(id: &str) -> String {
    completed(json!({"type": "CommandExecution", "id": "exec-1", "process_id": id})) + "\n"
}

fn stop_beside(log: &Path, message: &str) -> Value {
    crate::codex::cut(&json!({
        "hook_event_name": "Stop", "turn_id": "t", "stop_hook_active": false,
        "last_assistant_message": message, "transcript_path": log,
    }))
}

fn append(log: &Path, lines: &str) {
    let mut file = std::fs::File::options().append(true).open(log).unwrap();
    file.write_all(lines.as_bytes()).unwrap();
}

fn read_commands(codex: &mut Codex, view: &View) -> Option<Folded> {
    let over = view.open_commands.iter().filter_map(command_over);
    let over: Vec<Value> = over.collect();
    over.into_iter().map(|over| hook(codex, over)).last()
}

#[test]
fn ca15_a_background_command_holds_working_until_codex_logs_its_end() {
    let log = tempfile::NamedTempFile::new().unwrap();
    append(log.path(), &(running("1") + &running("2")));
    let mut codex = working();
    hook(&mut codex, stop_beside(log.path(), CLOSING));
    assert_eq!(shown(&report(&mut codex, Kind::Done)), ASKS);
    hook(&mut codex, prompt());
    report(&mut codex, Kind::Working);
    let end = command_ended("1");
    let (half_written, rest) = end.split_at(20);
    append(log.path(), half_written);
    hook(&mut codex, stop_beside(log.path(), "I will."));
    let reported = report(&mut codex, Kind::Done);
    assert_eq!(shown(&reported), RUNS);
    assert_eq!(reported.view.waits.len(), 2);
    assert!(read_commands(&mut codex, &reported.view).is_none());

    append(log.path(), rest);
    let one = read_commands(&mut codex, &reported.view).unwrap();
    assert_eq!(shown(&one), RUNS);
    append(log.path(), &command_ended("2"));
    let over = read_commands(&mut codex, &one.view).unwrap();
    assert_eq!(shown(&over), (Kind::Done, "done"));
    assert_eq!(over.view.finished, reported.view.finished + 1);
}

#[test]
fn ca15_only_a_command_codex_calls_running_holds() {
    let exited = json!({"1": {"session_id": 1, "status": "Exited", "in_use": false}});
    let whole =
        json!({"type": "world_state", "payload": {"full": true, "state": {}}}).to_string() + "\n";
    for log in [
        String::new(),
        running("1") + &command_ended("1"),
        running("1") + &sessions(exited),
        running("1") + &sessions(json!({"1": null})),
        running("1") + &whole,
    ] {
        let file = tempfile::NamedTempFile::new().unwrap();
        append(file.path(), &log);
        let mut codex = working();
        let announced = json!({"hook_event_name": "PreToolUse", "turn_id": "t",
            "tool_name": "Bash", "tool_use_id": "exec-1", "tool_input": {"command": "sleep 9"}});
        hook(&mut codex, announced);
        hook(&mut codex, stop_beside(file.path(), "Done."));
        assert_eq!(
            shown(&report(&mut codex, Kind::Done)).0,
            Kind::Done,
            "{log}"
        );
    }
}

#[test]
fn ca15_a_lost_command_ends_without_its_report() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("rollout.jsonl");
    let dropped = running("1") + &sessions(json!({"1": null}));
    for lost in [Some(dropped.as_str()), Some(""), None] {
        std::fs::write(&log, running("1")).unwrap();
        let mut codex = working();
        hook(&mut codex, stop_beside(&log, "It runs."));
        let reported = report(&mut codex, Kind::Done);
        assert_eq!(shown(&reported), RUNS);
        match lost {
            Some(lines) => std::fs::write(&log, lines).unwrap(),
            None => std::fs::remove_file(&log).unwrap(),
        }
        let over = read_commands(&mut codex, &reported.view).unwrap();
        assert_eq!(shown(&over).0, Kind::Done, "{lost:?}");
    }
}

#[test]
fn ca15_a_reopen_keeps_a_background_command() {
    let log = tempfile::NamedTempFile::new().unwrap();
    append(log.path(), &running("1"));
    let mut codex = working();
    hook(&mut codex, stop_beside(log.path(), "It runs."));
    let reported = report(&mut codex, Kind::Done).view;
    append(log.path(), &command_ended("1"));
    let mut codex = reopened(&reported);
    let kept = report(&mut codex, Kind::Done);
    assert_eq!(shown(&kept), RUNS);
    let over = read_commands(&mut codex, &kept.view).unwrap();
    assert_eq!(shown(&over).0, Kind::Done);
}
