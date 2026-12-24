use super::a7180_tests::{Fixture, fixture};
use crate::Observation;
use crate::claude_code::{Point, Provider, Toggles};
use crate::tests::*;
use async_trait::async_trait;
use contracts::Actor;
use contracts::decide::{Answer, Question};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::Notify;

#[derive(Clone, Debug)]
struct Recorded {
    point: Point,
    state: String,
    questions: Vec<Question>,
}

type Reply = (Option<Arc<Notify>>, Result<Vec<Answer>, String>);

struct FakeProvider {
    toggles: Toggles,
    recorded: Mutex<Vec<Recorded>>,
    replies: Mutex<VecDeque<Reply>>,
    arrived: Notify,
}

impl FakeProvider {
    fn new(toggles: Toggles, replies: Vec<Reply>) -> Arc<Self> {
        Arc::new(Self {
            toggles,
            recorded: Mutex::new(Vec::new()),
            replies: Mutex::new(replies.into()),
            arrived: Notify::new(),
        })
    }

    fn recorded(&self) -> Vec<Recorded> {
        self.recorded.lock().unwrap().clone()
    }

    async fn wait_requests(&self, count: usize) {
        loop {
            let notified = self.arrived.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.recorded.lock().unwrap().len() >= count {
                return;
            }
            notified.await;
        }
    }
}

#[async_trait]
impl Provider for FakeProvider {
    async fn answer(
        &self,
        _: Point,
        _: &str,
        _: &str,
        _: &[u8],
        _: Duration,
    ) -> Result<Value, String> {
        Err("unexpected untyped answer call".into())
    }

    async fn decide(
        &self,
        point: Point,
        state: String,
        questions: Vec<Question>,
        _bound: Duration,
    ) -> Result<Vec<Answer>, String> {
        self.recorded.lock().unwrap().push(Recorded {
            point,
            state,
            questions,
        });
        self.arrived.notify_waiters();
        let (gate, reply) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or((None, Err("no scripted reply".into())));
        if let Some(gate) = gate {
            gate.notified().await;
        }
        reply
    }
}

fn stop_on() -> Toggles {
    Toggles {
        stop_judge: true,
        ..Toggles::default()
    }
}

fn stop_shadow() -> Toggles {
    Toggles {
        stop_judge_shadow: true,
        ..Toggles::default()
    }
}

fn yes_no(yes: f64, confidence: f64) -> Answer {
    Answer::YesNo {
        id: "asks".into(),
        yes,
        confidence,
    }
}

fn choice(entries: &[(&str, f64)], confidence: f64) -> Answer {
    Answer::Choice {
        id: "question".into(),
        probabilities: entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), *v))
            .collect::<BTreeMap<_, _>>(),
        confidence,
    }
}

async fn read_log(path: &std::path::Path) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(text) = std::fs::read_to_string(path)
            && !text.is_empty()
        {
            return text;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "log never written: {}",
            path.display()
        );
        tokio::task::yield_now().await;
    }
}

async fn yield_settled() {
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn a7180f_an_unclear_stop_sends_one_decide_request_with_state_and_choice() {
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![(
            None,
            Ok(vec![
                yes_no(0.9, 0.9),
                choice(
                    &[
                        ("1. Did you want dark mode?", 0.1),
                        ("2. Or light mode?", 0.9),
                    ],
                    0.9,
                ),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn(
        "Updated /secret/worktree/file.rs with an earlier question?\n\nDid you want dark mode? Or light mode? Let me know.",
    );
    fixture.until("needs-you").await;
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    let requests = provider.recorded();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.point, Point::StopJudge);
    assert_eq!(req.questions.len(), 2);
    assert!(matches!(req.questions[0], Question::YesNo { .. }));
    match &req.questions[1] {
        Question::Choice { options, .. } => {
            assert_eq!(
                options,
                &vec![
                    "1. Did you want dark mode?".to_owned(),
                    "2. Or light mode?".to_owned(),
                ]
            );
        }
        other => panic!("expected Choice, got {other:?}"),
    }
    let serialized = serde_json::to_string(&req.questions).unwrap();
    assert!(!serialized.contains("Let me know"));
    assert!(!serialized.contains("earlier question"));
    assert!(!serialized.contains("/secret/worktree/file.rs"));
    let state: Value = serde_json::from_str(&req.state).unwrap();
    assert_eq!(state["hookEvent"], "Stop");
    assert_eq!(state["backgroundWork"], false);
    assert_eq!(
        state["closing"],
        "Did you want dark mode? Or light mode? Let me know."
    );
    assert!(!req.state.contains("/secret/worktree/file.rs"));
}

#[tokio::test]
async fn a7180f_a_stop_with_no_question_sentence_sends_no_choice() {
    for text in [
        "Here is what you asked for.",
        "See https://example.com/run?id=42 for your preview. Let me know.",
        "Check `a ? b : c` if you want. Let me know.",
    ] {
        let fixture = fixture(Err("built-in must not run"), None);
        let provider = FakeProvider::new(stop_on(), vec![(None, Ok(vec![yes_no(0.1, 0.1)]))]);
        fixture.shared.decide.publish(provider.toggles);
        fixture.shared.decide.bind(provider.clone());
        fixture.turn(text);
        provider.wait_requests(1).await;
        yield_settled().await;
        let requests = provider.recorded();
        assert_eq!(requests.len(), 1, "{text}");
        assert_eq!(requests[0].questions.len(), 1, "{text}");
        assert!(matches!(requests[0].questions[0], Question::YesNo { .. }));
        let state: Value = serde_json::from_str(&requests[0].state).unwrap();
        assert_eq!(state["closing"], text);
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 0, "{text}");
        if text == "Here is what you asked for." {
            let frame = json!({
                "id": "d1",
                "point": "stopJudge",
                "state": requests[0].state,
                "questions": requests[0].questions,
            });
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../extensions/really/test/frames/stop-no-question-sentence.json");
            let body = format!("{}\n", serde_json::to_string_pretty(&frame).unwrap());
            if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, body).unwrap();
            }
        }
    }
}

#[tokio::test]
async fn a7180f_the_state_holds_the_hook_event_the_tool_and_background_work() {
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![
            (None, Ok(vec![yes_no(0.1, 0.1)])),
            (None, Ok(vec![yes_no(0.1, 0.1)])),
        ],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.signal(json!({"hook_event_name": "UserPromptSubmit"}));
    fixture.signal(json!({
        "hook_event_name": "PreToolUse",
        "tool_use_id": "t1",
        "tool_name": "Bash",
        "tool_input": {"command": "cat /private/path/secret.txt"}
    }));
    fixture.signal(json!({"hook_event_name": "SubagentStart", "agent_id": "bg-1"}));
    fixture.signal(json!({
        "hook_event_name": "Stop",
        "last_assistant_message": "Here is what you asked for."
    }));
    provider.wait_requests(1).await;
    let first: Value = serde_json::from_str(&provider.recorded()[0].state).unwrap();
    assert_eq!(first["hookEvent"], "Stop");
    assert_eq!(first["tool"], "Bash");
    assert_eq!(first["backgroundWork"], true);
    assert!(!provider.recorded()[0].state.contains("/private/path"));

    fixture.signal(json!({"hook_event_name": "SubagentStop", "agent_id": "bg-1"}));
    fixture.signal(json!({"hook_event_name": "PostToolUse", "tool_use_id": "t1"}));
    fixture.turn("Let me know if anything else breaks.");
    provider.wait_requests(2).await;
    let second: Value = serde_json::from_str(&provider.recorded()[1].state).unwrap();
    assert_eq!(second["hookEvent"], "Stop");
    assert_eq!(second["tool"], Value::Null);
    assert_eq!(second["backgroundWork"], false);
    assert_eq!(second["closing"], "Let me know if anything else breaks.");
}

#[tokio::test]
async fn a7180f_the_closing_paragraph_is_read_from_the_last_4000_bytes() {
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(stop_on(), vec![(None, Ok(vec![yes_no(0.1, 0.1)]))]);
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    let tail = format!("{}Tell me which one.", "é".repeat(1991));
    fixture.turn(&format!("The first line is too old.\n{tail}"));
    provider.wait_requests(1).await;
    let state: Value = serde_json::from_str(&provider.recorded()[0].state).unwrap();
    assert_eq!(state["closing"], tail);
    assert_eq!(tail.len(), 4000);
}

#[tokio::test]
async fn a7180g_a_confident_yes_shows_needs_you_with_the_picked_sentence() {
    let fixture = fixture(Err("built-in must not run"), None);
    let long_second = format!("{}?", "option ".repeat(25).trim_end());
    let provider = FakeProvider::new(
        stop_on(),
        vec![
            (
                None,
                Ok(vec![
                    yes_no(0.9, 0.8),
                    choice(
                        &[("1. First choice?", 0.1), ("2. Second choice?", 0.9)],
                        0.9,
                    ),
                ]),
            ),
            (
                None,
                Ok(vec![
                    yes_no(0.95, 0.95),
                    choice(
                        &[("1. Short?", 0.1), (&format!("2. {long_second}"), 0.9)],
                        0.9,
                    ),
                ]),
            ),
        ],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("First choice? Second choice? Let me know.");
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: Second choice?");

    fixture.turn(&format!("Short? {long_second} Let me know."));
    fixture.until("needs-you").await;
    let label = fixture.status()["label"].as_str().unwrap().to_owned();
    let body = label.strip_prefix("asks: ").unwrap();
    assert!(body.chars().count() <= 121, "{label}");
    assert!(body.ends_with('…'), "{label}");
}

#[tokio::test]
async fn a7180i_a_confident_yes_with_a_low_yes_probability_keeps_the_rules_verdict() {
    disagreeing(yes_no(0.1, 0.9)).await;
}

#[tokio::test]
async fn a7180i_a_confident_no_with_a_high_yes_probability_keeps_the_rules_verdict() {
    disagreeing(yes_no(0.9, 0.1)).await;
}

async fn disagreeing(answer: Answer) {
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![(
            None,
            Ok(vec![
                answer,
                choice(&[("1. Did you want dark mode?", 0.9)], 0.9),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Did you want dark mode? Let me know.");
    let log = read_log(&fixture.shared.rail_view.data_dir.join("stop-check.log")).await;
    assert_eq!(fixture.status()["kind"], "idle");
    assert!(log.contains(&fixture.id), "{log}");
    assert!(log.contains("disagree"), "{log}");
    assert!(!log.contains("dark mode"), "{log}");
}

fn unsure_stop(
    built_in: Result<Option<&str>, &str>,
    gate: Option<&Arc<Notify>>,
    text: &str,
) -> Fixture {
    let fixture = fixture(built_in, gate);
    let provider = FakeProvider::new(stop_on(), vec![(None, Ok(vec![yes_no(0.45, 0.45)]))]);
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider);
    fixture.turn(text);
    fixture
}

async fn unsure_line(fixture: &Fixture) -> String {
    let log = read_log(&fixture.shared.rail_view.data_dir.join("decide.log")).await;
    assert_eq!(log.lines().count(), 1, "{log}");
    log.trim_end().split_once(' ').unwrap().1.to_owned()
}

fn stop_check(fixture: &Fixture) -> Option<String> {
    std::fs::read_to_string(fixture.shared.rail_view.data_dir.join("stop-check.log")).ok()
}

#[tokio::test]
async fn ed11b_an_unsure_stop_shows_the_question_the_built_in_finds() {
    let fixture = unsure_stop(
        Ok(Some("Keep the old cache?")),
        None,
        "The cache is old. Let me know.",
    );
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: Keep the old cache?");
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        unsure_line(&fixture).await,
        "stopJudge rules=asks provider=middle confidence=0.45"
    );
    assert_eq!(stop_check(&fixture), None);
}

#[tokio::test]
async fn ed11b_an_unsure_stop_the_built_in_reads_as_a_report_stays_idle() {
    let fixture = unsure_stop(Ok(None), None, "Keep the cache? Let me know.");
    assert_eq!(
        unsure_line(&fixture).await,
        "stopJudge rules=reports provider=middle confidence=0.45"
    );
    yield_settled().await;
    assert_eq!(fixture.status()["kind"], "idle");
    assert_eq!(stop_check(&fixture), None);
}

#[tokio::test]
async fn ed11b_an_unsure_stop_the_built_in_cannot_read_shows_needs_you() {
    for (built_in, text, label) in [
        (
            Err("no network"),
            "Keep the cache? Let me know.",
            "asks: Keep the cache?",
        ),
        (
            Err("no network"),
            "The cache is old. Let me know.",
            "asks: Let me know.",
        ),
        (
            Ok(Some("{}")),
            "Keep the cache? Let me know.",
            "asks: Keep the cache?",
        ),
    ] {
        let fixture = unsure_stop(built_in, None, text);
        fixture.until("needs-you").await;
        assert_eq!(fixture.status()["label"], label);
        assert_eq!(
            unsure_line(&fixture).await,
            "stopJudge rules=error provider=middle confidence=0.45"
        );
        let failure = stop_check(&fixture).unwrap();
        assert!(failure.contains("shows needs-you"), "{failure}");
        assert!(!failure.contains("stays idle"), "{failure}");
        assert!(!failure.contains("cache"), "{failure}");
    }
}

#[tokio::test(start_paused = true)]
async fn ed11b_an_unsure_stop_the_built_in_answers_late_shows_needs_you() {
    let gate = Arc::new(Notify::new());
    let fixture = unsure_stop(Ok(None), Some(&gate), "Keep the cache? Let me know.");
    for call in 1..=2 {
        fixture.settle(call).await;
        assert_eq!(fixture.status()["kind"], "idle", "{call}");
        tokio::time::advance(Duration::from_secs(21)).await;
    }
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: Keep the cache?");
    assert_eq!(
        unsure_line(&fixture).await,
        "stopJudge rules=late provider=middle confidence=0.45"
    );
}

#[tokio::test]
async fn ed11b_an_unsure_stop_the_agent_left_is_dropped() {
    let gate = Arc::new(Notify::new());
    let fixture = unsure_stop(
        Ok(Some("Keep the cache?")),
        Some(&gate),
        "Keep the cache? Let me know.",
    );
    fixture.settle(1).await;
    fixture.signal(json!({"hook_event_name": "UserPromptSubmit"}));
    let answered = fixture.shared.events.observed.notified();
    tokio::pin!(answered);
    answered.as_mut().enable();
    gate.notify_one();
    tokio::time::timeout(Duration::from_secs(5), answered)
        .await
        .expect("the answer arrives");
    yield_settled().await;
    assert_eq!(fixture.status()["kind"], "working");
}

#[tokio::test]
async fn a7180i_an_agreeing_answer_acts_as_a7180g_says() {
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![(
            None,
            Ok(vec![
                yes_no(0.5, 0.8),
                choice(&[("1. Did you want dark mode?", 0.9)], 0.9),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Did you want dark mode? Let me know.");
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: Did you want dark mode?");
}

#[tokio::test]
async fn a7180g_a_confident_no_leaves_the_agent_idle() {
    for confidence in [0.2, 0.05] {
        let fixture = fixture(Err("built-in must not run"), None);
        let provider = FakeProvider::new(
            stop_on(),
            vec![(None, Ok(vec![yes_no(confidence, confidence)]))],
        );
        fixture.shared.decide.publish(provider.toggles);
        fixture.shared.decide.bind(provider.clone());
        fixture.turn("Did you want dark mode? Let me know.");
        provider.wait_requests(1).await;
        yield_settled().await;
        assert_eq!(fixture.status()["kind"], "idle", "{confidence}");
        assert!(
            !fixture
                .shared
                .rail_view
                .data_dir
                .join("stop-check.log")
                .exists()
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a7180g_an_error_or_a_timeout_keeps_the_rules_verdict() {
    for reply in [Err("provider down".into()), Ok(vec![])] {
        let fixture = fixture(Err("built-in must not run"), None);
        let provider = FakeProvider::new(stop_on(), vec![(None, reply)]);
        fixture.shared.decide.publish(provider.toggles);
        fixture.shared.decide.bind(provider.clone());
        fixture.turn("Did you want dark mode? Let me know.");
        let log = read_log(&fixture.shared.rail_view.data_dir.join("stop-check.log")).await;
        assert_eq!(fixture.status()["kind"], "idle");
        assert!(log.contains(&fixture.id), "{log}");
        assert!(!log.contains("dark mode"), "{log}");
        assert_eq!(provider.recorded().len(), 1);
    }

    let gate = Arc::new(Notify::new());
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![(
            Some(gate.clone()),
            Ok(vec![
                yes_no(0.95, 0.95),
                choice(&[("1. Did you want dark mode?", 0.9)], 0.9),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Did you want dark mode? Let me know.");
    provider.wait_requests(1).await;
    tokio::time::advance(Duration::from_secs(21)).await;
    let log = read_log(&fixture.shared.rail_view.data_dir.join("stop-check.log")).await;
    assert!(
        log.contains(&fixture.id) && log.contains("20 seconds"),
        "{log}"
    );
    assert!(!log.contains("dark mode"), "{log}");
    gate.notify_one();
    yield_settled().await;
    assert_eq!(fixture.status()["kind"], "idle");
}

#[tokio::test]
async fn a7180g_an_answer_outside_the_choice_labels_the_first_question_sentence() {
    for answers in [
        vec![
            yes_no(0.95, 0.95),
            choice(&[("99. Invented question?", 0.99)], 0.95),
        ],
        vec![yes_no(0.95, 0.95), choice(&[], 0.0)],
        vec![yes_no(0.95, 0.95)],
    ] {
        let fixture = fixture(Err("built-in must not run"), None);
        let provider = FakeProvider::new(stop_on(), vec![(None, Ok(answers))]);
        fixture.shared.decide.publish(provider.toggles);
        fixture.shared.decide.bind(provider);
        fixture.turn("Keep the cache? Or drop it? Let me know.");
        fixture.until("needs-you").await;
        assert_eq!(fixture.status()["label"], "asks: Keep the cache?");
    }
}

#[tokio::test]
async fn a7180g_an_answer_for_a_turn_the_agent_left_is_dropped() {
    let gate = Arc::new(Notify::new());
    let fixture = fixture(Err("built-in must not run"), None);
    let provider = FakeProvider::new(
        stop_on(),
        vec![(
            Some(gate.clone()),
            Ok(vec![
                yes_no(0.95, 0.95),
                choice(&[("1. Keep the cache?", 0.95)], 0.95),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Keep the cache? Let me know.");
    provider.wait_requests(1).await;
    fixture.signal(json!({"hook_event_name": "UserPromptSubmit"}));
    let answered = fixture.shared.events.observed.notified();
    tokio::pin!(answered);
    answered.as_mut().enable();
    gate.notify_one();
    tokio::time::timeout(Duration::from_secs(5), answered)
        .await
        .expect("the answer arrives");
    yield_settled().await;
    assert_eq!(fixture.status()["kind"], "working");
}

#[tokio::test]
async fn a7180h_stops_from_many_agents_go_out_in_parallel() {
    let fixture = fixture(Err("built-in must not run"), None);
    let second = running_agent(&fixture.shared, None);
    fixture
        .shared
        .rail()
        .allocate_attempt(crate::rail::agent_id(&second).unwrap())
        .unwrap();
    let first_gate = Arc::new(Notify::new());
    let provider = FakeProvider::new(
        stop_on(),
        vec![
            (
                Some(first_gate.clone()),
                Ok(vec![
                    yes_no(0.95, 0.95),
                    choice(&[("1. First agent question?", 0.95)], 0.95),
                ]),
            ),
            (
                None,
                Ok(vec![
                    yes_no(0.95, 0.95),
                    choice(&[("1. Second agent question?", 0.95)], 0.95),
                ]),
            ),
        ],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());

    fixture.turn("First agent question? Let me know.");
    fixture
        .shared
        .observe(
            Actor::daemon(),
            &second,
            "1",
            Observation::Signal(json!({"hook_event_name": "UserPromptSubmit"})),
        )
        .unwrap();
    fixture
        .shared
        .observe(
            Actor::daemon(),
            &second,
            "1",
            Observation::Signal(json!({
                "hook_event_name": "Stop",
                "last_assistant_message": "Second agent question? Let me know."
            })),
        )
        .unwrap();

    provider.wait_requests(2).await;
    let second_status =
        || serde_json::to_value(fixture.shared.node(&second).unwrap()).unwrap()["status"].clone();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while second_status()["kind"] != "needs-you" {
        assert!(
            tokio::time::Instant::now() < deadline,
            "second never answered"
        );
        tokio::task::yield_now().await;
    }
    assert_eq!(second_status()["label"], "asks: Second agent question?");
    assert_eq!(fixture.status()["kind"], "idle");

    first_gate.notify_one();
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: First agent question?");
}

#[tokio::test]
async fn a7180h_shadow_mode_logs_both_verdicts_and_changes_nothing() {
    let fixture = fixture(Ok(Some("Keep the cache?")), None);
    let provider = FakeProvider::new(
        stop_shadow(),
        vec![(
            None,
            Ok(vec![
                yes_no(0.05, 0.05),
                choice(&[("1. Keep the cache?", 0.95)], 0.95),
            ]),
        )],
    );
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Keep the cache? Let me know.");
    fixture.until("needs-you").await;
    let log = read_log(&fixture.shared.rail_view.data_dir.join("decide.log")).await;
    assert_eq!(provider.recorded().len(), 1);
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(
        log.trim_end()
            .ends_with("stopJudge rules=asks provider=reports"),
        "{log}"
    );
    assert_eq!(fixture.status()["label"], "asks: Keep the cache?");
}

async fn shadow_line(reply: Result<Vec<Answer>, String>) -> String {
    let fixture = fixture(Ok(None), None);
    let provider = FakeProvider::new(stop_shadow(), vec![(None, reply)]);
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider);
    fixture.turn("Keep the cache? Let me know.");
    read_log(&fixture.shared.rail_view.data_dir.join("decide.log")).await
}

#[tokio::test]
async fn ed14_a_shadow_line_holds_the_rules_verdict_and_an_outcome_word() {
    for (reply, word) in [
        (Ok(vec![yes_no(0.95, 0.95)]), "asks"),
        (Ok(vec![yes_no(0.05, 0.05)]), "reports"),
        (Ok(vec![yes_no(0.5, 0.5)]), "middle"),
        (Err("no answer in 5 seconds".to_owned()), "late"),
        (Err("provider down".to_owned()), "error"),
    ] {
        let log = shadow_line(reply).await;
        let line = log.trim_end();
        let (time, rest) = line.split_once(' ').unwrap();
        assert!(
            time::OffsetDateTime::parse(time, &time::format_description::well_known::Rfc3339)
                .is_ok(),
            "{line}"
        );
        assert_eq!(
            rest,
            format!("stopJudge rules=reports provider={word}"),
            "{line}"
        );
    }
}

#[tokio::test]
async fn ed14_a_shadow_line_holds_no_message_text() {
    let log = shadow_line(Ok(vec![
        yes_no(0.95, 0.95),
        choice(&[("1. Keep the cache?", 0.95)], 0.95),
    ]))
    .await;
    assert!(!log.contains("cache"), "{log}");
    assert!(!log.contains("Let me know"), "{log}");
}

#[tokio::test]
async fn a7180h_a_toggle_off_leaves_a7180b_unchanged() {
    let fixture = fixture(Ok(Some("Built-in question?")), None);
    let provider = FakeProvider::new(Toggles::default(), vec![(None, Ok(vec![yes_no(0.1, 0.1)]))]);
    fixture.shared.decide.publish(provider.toggles);
    fixture.shared.decide.bind(provider.clone());
    fixture.turn("Here is what you asked for.");
    fixture.until("needs-you").await;
    assert_eq!(fixture.status()["label"], "asks: Built-in question?");
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    assert!(provider.recorded().is_empty());
    assert!(
        !fixture
            .shared
            .rail_view
            .data_dir
            .join("decide.log")
            .exists()
    );
}
