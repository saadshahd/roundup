use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agents::claude_code::{Point, Provider, Toggles};
use contracts::{Kind, Status};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::common::{Fixture, log_to_stderr, logged, status_of};

const ON: Toggles = Toggles {
    stop_judge: false,
    placement: false,
    start_screen: false,
    stop_judge_shadow: false,
    placement_shadow: false,
    start_screen_shadow: false,
    screen_ask: true,
    screen_ask_shadow: false,
    permission_advice: false,
};

struct Fake {
    answer: Mutex<Result<Value, String>>,
    asks: Mutex<Vec<String>>,
    hold_first: AtomicBool,
    held: Notify,
    log: std::path::PathBuf,
}

impl Fake {
    fn new(answer: Result<Value, String>, log: std::path::PathBuf) -> Self {
        Self {
            answer: Mutex::new(answer),
            asks: Mutex::default(),
            hold_first: AtomicBool::new(false),
            held: Notify::new(),
            log,
        }
    }

    fn asked(&self) -> usize {
        self.asks.lock().unwrap().len()
    }
}

#[async_trait::async_trait]
impl Provider for Fake {
    async fn answer(
        &self,
        point: Point,
        _: &str,
        _: &str,
        input: &[u8],
        _: Duration,
    ) -> Result<Value, String> {
        assert_eq!(point, Point::ScreenAsk);
        self.asks
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(input).into_owned());
        if self.hold_first.swap(false, Ordering::SeqCst) {
            self.held.notified().await;
        }
        self.answer.lock().unwrap().clone()
    }

    fn log(&self) -> Option<std::path::PathBuf> {
        Some(self.log.clone())
    }
}

fn yes(confidence: f64) -> Result<Value, String> {
    Ok(json!({"asks": true, "confidence": confidence}))
}

struct Rig {
    f: Fixture,
    fake: std::sync::Arc<Fake>,
    id: String,
    terminal: String,
    other: Option<(String, String)>,
}

async fn agent(f: &Fixture) -> (String, String) {
    let node = f.spawn(None, None).await.unwrap();
    f.agents.program_for_test(&node.id);
    let terminal = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .and_then(|n| n.terminal_id())
        .unwrap();
    (node.id.clone(), terminal)
}

async fn rig(toggles: Toggles, answer: Result<Value, String>) -> Rig {
    rig_of(toggles, answer, false).await
}

async fn rig_of(toggles: Toggles, answer: Result<Value, String>, two: bool) -> Rig {
    let f = Fixture::running("sleep 600");
    let log = f.dir.path().join("decide.log");
    let fake = std::sync::Arc::new(Fake::new(answer, log));
    let slot = f.agents.decide_slot_for_test();
    slot.bind(fake.clone());
    slot.publish(toggles);
    let (id, terminal) = agent(&f).await;
    let other = if two { Some(agent(&f).await) } else { None };
    tokio::time::pause();
    Rig {
        f,
        fake,
        id,
        terminal,
        other,
    }
}

async fn real_pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
    tokio::task::yield_now().await;
}

async fn settle() {
    for _ in 0..30 {
        real_pause(2).await;
    }
}

async fn quiet(seconds: u64) {
    for _ in 0..seconds * 2 {
        tokio::time::advance(Duration::from_millis(500)).await;
        settle().await;
    }
}

impl Rig {
    async fn say(&self, text: &str) {
        self.f
            .terminals
            .write(&self.terminal, format!("{text}\r").as_bytes())
            .await
            .unwrap();
        for _ in 0..500 {
            let lines = self
                .f
                .terminals
                .read_screen(&self.terminal, None)
                .unwrap()
                .lines;
            if lines.iter().any(|line| line.contains(text)) {
                return;
            }
            real_pause(10).await;
        }
        panic!("{text} never reached the screen");
    }

    async fn kind(&self) -> (Kind, String) {
        let tree = self.f.tree().await;
        let status = status_of(&tree, &self.id);
        (status.kind, status.label.clone())
    }

    fn report(&self, kind: Kind, label: &str) {
        let status = Status {
            kind,
            label: label.into(),
            since: 1,
            finished: "0".into(),
            waiting: None,
        };
        let blocked = (kind == Kind::NeedsYou).then_some(terminal::BlockedKind::Question);
        self.f
            .agents
            .observe_program_status(&self.terminal, status, blocked);
    }
}

#[tokio::test]
async fn ps13_a_quiet_agent_sends_one_decide_request_with_the_last_lines() {
    let r = rig(ON, yes(0.1)).await;
    r.say("Pick one?").await;
    quiet(1).await;
    assert_eq!(r.fake.asked(), 0);
    quiet(2).await;
    assert_eq!(r.fake.asked(), 1);
    quiet(10).await;
    assert_eq!(r.fake.asked(), 1);
}

#[tokio::test]
async fn ps13_a_blocked_report_sends_no_request() {
    let r = rig(ON, yes(0.9)).await;
    r.report(Kind::NeedsYou, "pick");
    quiet(6).await;
    assert_eq!(r.fake.asked(), 0);
    assert_eq!(r.kind().await, (Kind::NeedsYou, "pick".into()));
}

#[tokio::test]
async fn ps13_output_ends_the_stretch_and_the_next_quiet_one_asks_again() {
    let r = rig(ON, yes(0.1)).await;
    r.say("first").await;
    quiet(3).await;
    assert_eq!(r.fake.asked(), 1);
    r.say("second").await;
    quiet(3).await;
    assert_eq!(r.fake.asked(), 2);
}

#[tokio::test]
async fn ps13_the_state_holds_the_kind_and_the_last_lines_only() {
    let r = rig(ON, yes(0.1)).await;
    for n in 1..=30 {
        r.say(&format!("line{n:02}")).await;
    }
    quiet(3).await;
    let input = r.fake.asks.lock().unwrap()[0].clone();
    let mut lines = input.lines();
    assert_eq!(lines.next(), Some("kind: working"));
    let rest: Vec<&str> = lines.collect();
    assert_eq!(rest.len(), 20);
    assert_eq!(rest.last(), Some(&"line30"));
    assert!(!input.contains("line01") && !input.contains("line10"));
    assert!(!input.contains(r.f.dir.path().to_str().unwrap()));
}

#[tokio::test]
async fn ps14_a_confident_yes_shows_needs_you_with_the_question_line() {
    let r = rig(ON, yes(0.9)).await;
    r.say("Which one?").await;
    r.say("ready").await;
    quiet(3).await;
    assert_eq!(r.kind().await, (Kind::NeedsYou, "Which one?".into()));
    quiet(6).await;
    assert_eq!(r.kind().await.0, Kind::NeedsYou);
}

#[tokio::test]
async fn ps14_a_confident_no_and_the_middle_band_keep_the_programs_report() {
    for answer in [
        Ok(json!({"asks": false, "confidence": 0.9})),
        yes(0.5),
        yes(0.2),
    ] {
        let r = rig(ON, answer).await;
        r.say("Which one?").await;
        quiet(3).await;
        assert_eq!(r.fake.asked(), 1);
        assert_eq!(r.kind().await.0, Kind::Working);
        tokio::time::resume();
    }
}

#[tokio::test]
async fn ed11b_a_middle_band_screen_answer_logs_no_failure() {
    log_to_stderr();
    let r = rig(ON, yes(0.5)).await;
    r.say("Which one?").await;
    quiet(3).await;
    assert_eq!(r.fake.asked(), 1);
    assert!(!logged().iter().any(|l| l.contains("is unanswered")));
}

#[tokio::test]
async fn ps14_an_error_or_a_timeout_keeps_the_programs_report() {
    let r = rig(ON, Err("provider down".into())).await;
    r.say("Which one?").await;
    quiet(3).await;
    assert_eq!((r.fake.asked(), r.kind().await.0), (1, Kind::Working));
    tokio::time::resume();

    let r = rig(ON, yes(0.9)).await;
    r.fake.hold_first.store(true, Ordering::SeqCst);
    r.say("Which one?").await;
    quiet(30).await;
    assert_eq!((r.fake.asked(), r.kind().await.0), (1, Kind::Working));
}

#[tokio::test]
async fn ps14_a_blocked_report_wins_over_the_model() {
    let r = rig(ON, yes(0.9)).await;
    r.fake.hold_first.store(true, Ordering::SeqCst);
    r.say("Which one?").await;
    quiet(3).await;
    r.report(Kind::NeedsYou, "pick");
    r.fake.held.notify_one();
    quiet(1).await;
    assert_eq!(r.kind().await, (Kind::NeedsYou, "pick".into()));
}

#[tokio::test]
async fn ps14_an_answer_after_new_output_is_dropped() {
    let r = rig(ON, yes(0.9)).await;
    r.fake.hold_first.store(true, Ordering::SeqCst);
    r.say("Which one?").await;
    quiet(3).await;
    r.say("moving on").await;
    r.fake.held.notify_one();
    quiet(1).await;
    assert_eq!(r.kind().await.0, Kind::Working);
}

#[tokio::test]
async fn ps14_a_model_needs_you_ends_on_the_next_output() {
    let r = rig(ON, yes(0.9)).await;
    r.say("Which one?").await;
    quiet(3).await;
    assert_eq!(r.kind().await.0, Kind::NeedsYou);
    r.say("answered").await;
    quiet(1).await;
    assert_eq!(r.kind().await.0, Kind::Working);
}

#[tokio::test]
async fn ps15_quiet_agents_go_out_in_parallel() {
    let r = rig_of(ON, yes(0.9), true).await;
    let (other, other_terminal) = r.other.clone().unwrap();
    r.fake.hold_first.store(true, Ordering::SeqCst);
    for terminal in [&r.terminal, &other_terminal] {
        r.f.terminals
            .write(terminal, b"Which one?\r")
            .await
            .unwrap();
    }
    settle().await;
    quiet(4).await;
    let tree = r.f.tree().await;
    let kinds = [status_of(&tree, &r.id).kind, status_of(&tree, &other).kind];
    assert_eq!(r.fake.asked(), 2);
    assert!(kinds.contains(&Kind::NeedsYou) && kinds.contains(&Kind::Working));
}

#[tokio::test]
async fn ps15_shadow_mode_logs_both_and_changes_nothing() {
    let toggles = Toggles {
        screen_ask: false,
        screen_ask_shadow: true,
        ..ON
    };
    let r = rig(toggles, yes(0.9)).await;
    r.say("Which one?").await;
    quiet(3).await;
    assert_eq!(r.fake.asked(), 1);
    assert_eq!(r.kind().await.0, Kind::Working);
    let log = std::fs::read_to_string(&r.fake.log).unwrap();
    assert!(log.contains("screenAsk rules=working provider="), "{log}");
}

#[tokio::test]
async fn ps15_a_toggle_off_asks_no_provider_and_reads_no_screen() {
    let r = rig(Toggles::default(), yes(0.9)).await;
    r.say("Which one?").await;
    quiet(6).await;
    assert_eq!(r.fake.asked(), 0);
    assert!(!r.fake.log.exists());
    assert_eq!(r.kind().await.0, Kind::Working);
}

#[test]
fn ps15_the_screen_ask_toggle_is_off_by_default() {
    let toggles: Toggles = serde_json::from_str("{}").unwrap();
    assert!(!toggles.screen_ask && !toggles.screen_ask_shadow);
}
