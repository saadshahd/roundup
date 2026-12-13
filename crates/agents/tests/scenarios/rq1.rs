use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::ClaudeCode;
use agents::{AgentAdapter, Observation};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

const HOOKS: &str = include_str!("../fixtures/repl_question/hooks.jsonl");
const TITLES: &str = include_str!("../fixtures/repl_question/titles.jsonl");

fn millis(line: &Value) -> i64 {
    let at = OffsetDateTime::parse(line["ts"].as_str().unwrap(), &Rfc3339).unwrap();
    i64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap()
}

pub fn lines(jsonl: &str) -> Vec<Value> {
    jsonl
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub fn timeline() -> Vec<(i64, Observation)> {
    let hooks = lines(HOOKS)
        .into_iter()
        .map(|line| (millis(&line), Observation::Signal(line["payload"].clone())));
    let titles = lines(TITLES).into_iter().map(|line| {
        (
            millis(&line),
            Observation::Title(line["title"].as_str().unwrap().into()),
        )
    });
    let mut all: Vec<_> = hooks.chain(titles).collect();
    all.sort_by_key(|(ms, _)| *ms);
    all
}

#[test]
fn rq1_the_fixture_replays_into_the_adapter() {
    let now = Arc::new(AtomicI64::new(0));
    let clock = Arc::clone(&now);
    let mut adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));

    let events = timeline();
    assert_eq!(events.len(), lines(HOOKS).len() + lines(TITLES).len());
    let asked = events.iter().any(|(_, o)| {
        matches!(o, Observation::Signal(p)
            if p["hook_event_name"] == "PermissionRequest" && p["tool_name"] == "AskUserQuestion")
    });
    assert!(asked, "the fixture holds the question's PermissionRequest");
    for (ms, observation) in events {
        now.store(ms, Ordering::SeqCst);
        adapter.observe(observation);
    }
}
