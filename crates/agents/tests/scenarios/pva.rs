use std::sync::Mutex;
use std::time::Duration;

use agents::claude_code::{Point, Provider, Toggles};
use contracts::decide::{Answer, Question};
use contracts::{Actor, ActorKind};
use rpc::{Module, RpcError};
use serde_json::{Value, json};

use crate::common::{Fixture, GATED, status_of, until_file, until_holds};

struct Fake {
    toggles: Toggles,
    yes: f64,
    confidence: f64,
    delay: Duration,
    asked: Mutex<Vec<String>>,
    log: std::path::PathBuf,
}

#[async_trait::async_trait]
impl Provider for Fake {
    async fn answer(
        &self,
        _: Point,
        _: &str,
        _: &str,
        _: &[u8],
        _: Duration,
    ) -> Result<Value, String> {
        Err("PVA asks typed questions only".into())
    }

    async fn decide(
        &self,
        point: Point,
        state: String,
        questions: Vec<Question>,
        _: Duration,
    ) -> Result<Vec<Answer>, String> {
        assert_eq!(point, Point::PermissionAdvice);
        self.asked.lock().unwrap().push(state);
        tokio::time::sleep(self.delay).await;
        Ok(questions
            .iter()
            .map(|question| Answer::YesNo {
                id: question.id().to_owned(),
                yes: self.yes,
                confidence: self.confidence,
            })
            .collect())
    }

    fn toggles(&self) -> Option<Toggles> {
        Some(self.toggles)
    }

    fn log(&self) -> Option<std::path::PathBuf> {
        Some(self.log.clone())
    }
}

fn advising() -> Toggles {
    Toggles {
        permission_advice: true,
        ..Toggles::default()
    }
}

struct Rig {
    f: Fixture,
    fake: std::sync::Arc<Fake>,
    id: String,
}

async fn rig(toggles: Toggles) -> Rig {
    rig_with(toggles, (0.9, 0.9), Duration::ZERO).await
}

async fn rig_with(toggles: Toggles, (yes, confidence): (f64, f64), delay: Duration) -> Rig {
    let f = Fixture::running(GATED);
    let fake = std::sync::Arc::new(Fake {
        toggles,
        yes,
        confidence,
        delay,
        asked: Mutex::default(),
        log: f.dir.path().join("decide.log"),
    });
    f.agents.decide_slot_for_test().bind(fake.clone());
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    Rig {
        f,
        fake,
        id: node.base.id,
    }
}

impl Rig {
    async fn hook(&self, payload: Value) {
        let attempt = self.f.attempt(&self.id).await;
        self.f
            .call(
                "agent.signal",
                json!({"id": self.id, "attempt": attempt, "payload": payload}),
            )
            .await
            .unwrap();
    }

    async fn permission(&self, as_agent: bool) -> Result<bool, RpcError> {
        let mut ctx = self.f.ctx();
        if as_agent {
            ctx.actor = Actor {
                kind: ActorKind::Agent,
                id: self.id.clone(),
                parent: None,
            };
        }
        let reply = self
            .f
            .agents
            .call(
                &ctx,
                "agent.permissionAdvice",
                json!({"id": self.id, "payload": prompt("PermissionRequest")}),
            )
            .await?;
        Ok(reply["allow"].as_bool().unwrap())
    }

    fn asked(&self) -> usize {
        self.fake.asked.lock().unwrap().len()
    }
}

const SECRET: &str = "curl -H 'Authorization: Bearer abc123' example.com";

fn prompt(event: &str) -> Value {
    json!({"hook_event_name": event, "tool_name": "Bash", "tool_input": {"command": SECRET}})
}

#[tokio::test]
async fn pva2_a_prompt_gets_one_verdict_line_and_its_answer_joins_it() {
    let r = rig(advising()).await;
    r.hook(prompt("PermissionRequest")).await;
    until_holds("the advisor is asked", || r.asked() == 1).await;
    r.hook(prompt("PostToolUse")).await;
    let log = until_file(&r.fake.log).await;
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 1, "{log}");
    let line = lines[0];
    assert!(
        line.contains(&format!(
            "permissionAdvice rules=agent={} tool=Bash input=",
            r.id
        )),
        "{line}"
    );
    assert!(
        line.contains(" answer=allow provider=approve yes=0.9 confidence=0.9"),
        "{line}"
    );
    assert!(!line.contains("abc123"), "{line}");
}

#[tokio::test]
async fn pva2_the_turn_end_answers_an_open_prompt_deny() {
    let r = rig(advising()).await;
    r.hook(prompt("PermissionRequest")).await;
    until_holds("the advisor is asked", || r.asked() == 1).await;
    r.hook(json!({"hook_event_name": "Stop", "last_assistant_message": "Done."}))
        .await;
    let log = until_file(&r.fake.log).await;
    assert!(log.contains(" answer=deny provider=approve "), "{log}");
}

#[tokio::test]
async fn pva2_a_verdict_changes_no_status() {
    let mut seen = Vec::new();
    for toggles in [Toggles::default(), advising()] {
        let r = rig(toggles).await;
        r.hook(prompt("PermissionRequest")).await;
        if toggles.permission_advice {
            until_holds("the advisor is asked", || r.asked() == 1).await;
        }
        let tree = r.f.tree().await;
        let status = status_of(&tree, &r.id);
        seen.push((status.kind, status.label.clone(), status.waiting.clone()));
    }
    assert_eq!(seen[0], seen[1]);
}

#[tokio::test]
async fn pva1_a_doors_prompt_gets_no_record() {
    let r = rig(advising()).await;
    let workstream = r.f.workstream("team", None).await;
    let door =
        r.f.call("rail.startDoor", json!({"id": workstream}))
            .await
            .unwrap();
    let door = Rig {
        id: door["id"].as_str().unwrap().to_owned(),
        ..r
    };
    door.hook(prompt("PermissionRequest")).await;
    door.hook(prompt("PostToolUse")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(door.asked(), 0);
    assert!(!door.fake.log.exists());
}

#[tokio::test]
async fn pva1_an_off_point_asks_no_provider_and_logs_nothing() {
    let r = rig(Toggles::default()).await;
    r.hook(prompt("PermissionRequest")).await;
    r.hook(prompt("PostToolUse")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.asked(), 0);
    assert!(!r.fake.log.exists());
}

#[tokio::test]
async fn pva5_an_approve_verdict_allows_the_prompt() {
    let r = rig(advising()).await;
    assert!(r.permission(true).await.unwrap());
}

#[tokio::test]
async fn pva5_a_hold_or_unsure_verdict_leaves_the_prompt() {
    for verdict in [(0.1, 0.9), (0.6, 0.6)] {
        let r = rig_with(advising(), verdict, Duration::ZERO).await;
        assert!(!r.permission(true).await.unwrap(), "{verdict:?}");
        assert_eq!(r.asked(), 1);
    }
}

#[tokio::test]
async fn pva5_a_late_verdict_leaves_the_prompt_within_the_wait() {
    let r = rig_with(advising(), (0.9, 0.9), Duration::from_secs(5)).await;
    let started = std::time::Instant::now();
    assert!(!r.permission(true).await.unwrap());
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn pva5_an_off_switch_never_allows_and_asks_nothing() {
    let r = rig(Toggles::default()).await;
    assert!(!r.permission(true).await.unwrap());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(r.asked(), 0);
}

#[tokio::test]
async fn pva5_the_signal_and_the_hook_ask_once_and_the_verdict_is_logged() {
    let r = rig(advising()).await;
    r.hook(prompt("PermissionRequest")).await;
    assert!(r.permission(true).await.unwrap());
    r.hook(prompt("PostToolUse")).await;
    let log = until_file(&r.fake.log).await;
    assert!(log.contains(" answer=allow provider=approve "), "{log}");
    assert_eq!(r.asked(), 1);
}

#[tokio::test]
async fn pva5_only_the_prompting_agent_may_ask() {
    let r = rig(advising()).await;
    assert!(r.permission(false).await.is_err());
    assert_eq!(r.asked(), 0);
}
