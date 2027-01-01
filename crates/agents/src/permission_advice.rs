use std::sync::PoisonError;
use std::time::Duration;

use contracts::decide::{Answer, Question};
use contracts::extension::DecideVerdict;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::Shared;
use crate::claude_code::decide::{Decider, Mode, Point, log_beside};
use crate::core::here;

const BOUND: Duration = Duration::from_secs(20);

const WAIT: Duration = Duration::from_millis(2500);

const OFF: &str = "off";

const SURE: f64 = 0.8;

const NOT_PERMISSIONS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

const TURN_ENDS: [&str; 4] = ["UserPromptSubmit", "Stop", "StopFailure", "SessionEnd"];

const ASK: &str = "Would the user allow this tool call if asked?";

pub(crate) type Key = (String, String, String);

pub(crate) type Verdict = watch::Receiver<Option<String>>;

pub(crate) struct Prompt {
    tool: String,
    input: String,
    verdict: Verdict,
}

struct Asked {
    said: Option<watch::Sender<Option<String>>>,
    state: String,
    key: Key,
    shared: std::sync::Weak<Shared>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        if self.said.is_none() {
            return;
        }
        if let Some(shared) = self.shared.upgrade() {
            shared
                .advice
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&self.key);
        }
    }
}

fn tool_name(payload: &Value) -> String {
    prompted(payload).unwrap_or_default().to_owned()
}

fn hash(input: &Value) -> String {
    let digest = Sha256::digest(input.to_string().as_bytes());
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn state(tool: &str, input: &Value, cwd: &Value) -> String {
    json!({
        "tool": tool,
        "input": input,
        "cwd": cwd,
    })
    .to_string()
}

enum PromptKind {
    Claude,
    Direct,
}

fn request(payload: &Value) -> Option<(PromptKind, &str, &Value, &Value)> {
    if let Some(tool) = prompted(payload) {
        return Some((
            PromptKind::Claude,
            tool,
            &payload["tool_input"],
            &payload["cwd"],
        ));
    }
    if !matches!(
        crate::agy::decision(&crate::agy::Rules::default(), payload),
        crate::agy::Settlement::AskDoor(_)
    ) {
        return None;
    }
    crate::agy::permission_request(payload)
        .map(|(tool, input, cwd)| (PromptKind::Direct, tool, input, cwd))
}

fn prompted(payload: &Value) -> Option<&str> {
    let tool = payload["tool_name"].as_str().unwrap_or_default();
    (payload["hook_event_name"].as_str() == Some("PermissionRequest")
        && !tool.is_empty()
        && !NOT_PERMISSIONS.contains(&tool))
    .then_some(tool)
}

fn step(
    open: &mut Vec<Prompt>,
    payload: &Value,
    advise: impl FnOnce(&str, &str) -> Option<Verdict>,
) -> Vec<(Prompt, &'static str)> {
    if let Some(tool) = prompted(payload) {
        let input = hash(&payload["tool_input"]);
        if let Some(verdict) = advise(tool, &input) {
            open.push(Prompt {
                tool: tool.to_owned(),
                input,
                verdict,
            });
        }
        return Vec::new();
    }
    let tool = payload["tool_name"].as_str().unwrap_or_default();
    match payload["hook_event_name"].as_str() {
        Some("PostToolUse" | "PostToolUseFailure") => {
            let input = hash(&payload["tool_input"]);
            let (same, rest): (Vec<_>, Vec<_>) = open
                .drain(..)
                .partition(|prompt| prompt.tool == tool && prompt.input == input);
            *open = rest;
            let newest = same.len().saturating_sub(1);
            same.into_iter()
                .enumerate()
                .map(|(at, prompt)| (prompt, if at == newest { "allow" } else { "deny" }))
                .collect()
        }
        Some(event) if TURN_ENDS.contains(&event) => {
            open.drain(..).map(|prompt| (prompt, "deny")).collect()
        }
        _ => Vec::new(),
    }
}

fn yes_no(answers: &[Answer]) -> Result<(f64, f64), String> {
    match answers {
        [
            Answer::YesNo {
                yes, confidence, ..
            },
        ] => Ok((*yes, *confidence)),
        _ => Err("the answer does not fit the question".into()),
    }
}

fn weigh((yes, confidence): (f64, f64)) -> DecideVerdict {
    match (yes >= 0.5, confidence >= SURE) {
        (_, false) => DecideVerdict::Unsure,
        (true, true) => DecideVerdict::Approve,
        (false, true) => DecideVerdict::Hold,
    }
}

pub(crate) fn advice(answers: &[Answer]) -> Result<DecideVerdict, String> {
    yes_no(answers).map(weigh)
}

fn verdict(answers: &[Answer]) -> String {
    yes_no(answers).map_or_else(
        |cause| format!("error: {cause}"),
        |(yes, confidence)| {
            let word = match weigh((yes, confidence)) {
                DecideVerdict::Approve => "approve",
                DecideVerdict::Hold => "hold",
                _ => "unsure",
            };
            format!("{word} yes={yes} confidence={confidence}")
        },
    )
}

fn approves(said: Option<&str>) -> bool {
    said.is_some_and(|said| said.starts_with("approve "))
}

impl Shared {
    pub(super) fn advise_permission(
        &self,
        open: &mut Vec<Prompt>,
        id: &str,
        payload: &Value,
    ) -> Option<crate::events::Job> {
        let mut asked = None;
        let answered = step(open, payload, |tool, input| {
            let key = (id.to_owned(), tool.to_owned(), input.to_owned());
            let mut advice = self.advice.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(verdict) = advice.get(&key) {
                return Some(verdict.clone());
            }
            let (said, verdict) = watch::channel(None);
            advice.insert(key, verdict.clone());
            asked = Some((said, state(tool, &payload["tool_input"], &payload["cwd"])));
            Some(verdict)
        });
        {
            let mut advice = self.advice.lock().unwrap_or_else(PoisonError::into_inner);
            for (prompt, _) in &answered {
                advice.remove(&(id.to_owned(), prompt.tool.clone(), prompt.input.clone()));
            }
            if payload["hook_event_name"]
                .as_str()
                .is_some_and(|event| TURN_ENDS.contains(&event))
            {
                advice.retain(|(agent, _, _), _| agent != id);
            }
        }
        if asked.is_none() && answered.is_empty() {
            return None;
        }
        let id = id.to_owned();
        let asked = asked.map(|(said, state)| Asked {
            said: Some(said),
            state,
            key: (id.clone(), tool_name(payload), hash(&payload["tool_input"])),
            shared: self.me.clone(),
        });
        Some(Box::new(move |shared| {
            let Some(shared) = shared.me.upgrade() else {
                return Ok(());
            };
            tokio::spawn(async move {
                let _ = crate::lane::unlaned()
                    .joined(move || {
                        let decider = Decider::slotted(shared.decide.clone());
                        if let Some(mut asked) = asked
                            && let Some(said) = asked.said.take()
                        {
                            if decider.mode(Point::PermissionAdvice) == Some(Mode::On) {
                                shared.ask_advisor(&id, said, std::mem::take(&mut asked.state));
                            } else {
                                said.send_replace(Some(OFF.to_owned()));
                            }
                        }
                        if answered.is_empty() || shared.is_door(&id) {
                            return;
                        }
                        let log = decider
                            .log_path()
                            .unwrap_or_else(|| shared.rail_view.data_dir.join("decide.log"));
                        for (prompt, answer) in answered {
                            let said = prompt.verdict.borrow().clone();
                            if said.as_deref() == Some(OFF) {
                                continue;
                            }
                            let record = format!(
                                "agent={id} tool={} input={} answer={answer}",
                                prompt.tool, prompt.input
                            );
                            log_beside(
                                &log,
                                Point::PermissionAdvice,
                                &record,
                                said.as_deref().unwrap_or("late"),
                            );
                        }
                    })
                    .await;
            });
            Ok(())
        }))
    }

    pub(crate) async fn permission_allowed(&self, id: &str, payload: &Value) -> bool {
        let Some((kind, tool, input, cwd)) = request(payload) else {
            return false;
        };
        let on =
            Decider::slotted(self.decide.clone()).mode(Point::PermissionAdvice) == Some(Mode::On);
        if !on || self.is_door_on_core(id).await {
            return false;
        }
        let state = state(tool, input, cwd);
        let mut verdict = match kind {
            PromptKind::Claude => self.verdict(id, tool, &hash(input), state),
            PromptKind::Direct => {
                let (said, verdict) = watch::channel(None);
                self.ask_advisor(id, said, state);
                verdict
            }
        };
        let said = tokio::time::timeout(WAIT, verdict.wait_for(Option::is_some)).await;
        matches!(said, Ok(Ok(said)) if approves(said.as_deref()))
    }

    fn verdict(&self, id: &str, tool: &str, input: &str, state: String) -> Verdict {
        let key = (id.to_owned(), tool.to_owned(), input.to_owned());
        let mut advice = self.advice.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(verdict) = advice.get(&key) {
            return verdict.clone();
        }
        let (said, verdict) = watch::channel(None);
        advice.insert(key, verdict.clone());
        drop(advice);
        self.ask_advisor(id, said, state);
        verdict
    }

    pub(crate) fn is_door(&self, id: &str) -> bool {
        crate::core::State::of(self).is_door(id)
    }

    async fn is_door_on_core(&self, id: &str) -> bool {
        let Some(shared) = self.me.upgrade() else {
            return self.is_door(id);
        };
        let id = id.to_owned();
        shared
            .on_state(here!(), move |state| state.is_door(&id))
            .await
    }

    fn ask_advisor(&self, id: &str, said: watch::Sender<Option<String>>, state: String) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let id = id.to_owned();
        tokio::spawn(async move {
            if shared.is_door_on_core(&id).await {
                return;
            }
            let question = Question::YesNo {
                id: "allow".into(),
                ask: ASK.into(),
            };
            let reply = Decider::slotted(shared.decide.clone())
                .decide_typed(Point::PermissionAdvice, state, vec![question], BOUND)
                .await;
            let verdict =
                reply.map_or_else(|err| format!("error: {err}"), |answers| verdict(&answers));
            said.send_replace(Some(verdict));
        });
    }
}

impl crate::core::State<'_> {
    pub(crate) fn is_door(&self, id: &str) -> bool {
        crate::rail::agent_id(id)
            .and_then(|node| self.rail().node(node))
            .is_ok_and(|node| node.kind() == contracts::agent::NodeKind::Workstream)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn hook(event: &str, tool: &str, command: &str) -> Value {
        json!({"hook_event_name": event, "tool_name": tool, "tool_input": {"command": command}})
    }

    fn advised(_: &str, _: &str) -> Option<Verdict> {
        Some(watch::channel(None).1)
    }

    fn answered(answers: &[(Prompt, &'static str)]) -> Vec<(String, &'static str)> {
        answers
            .iter()
            .map(|(prompt, answer)| (prompt.tool.clone(), *answer))
            .collect()
    }

    #[test]
    fn pva2_a_run_answers_only_its_own_prompt_and_the_turn_end_the_rest() {
        let mut open = Vec::new();
        step(&mut open, &hook("PermissionRequest", "Bash", "ls"), advised);
        step(
            &mut open,
            &hook("PermissionRequest", "Bash", "rm x"),
            advised,
        );
        assert_eq!(open.len(), 2);
        let ran = step(&mut open, &hook("PostToolUse", "Bash", "ls"), advised);
        assert_eq!(answered(&ran), [("Bash".to_owned(), "allow")]);
        assert!(step(&mut open, &hook("PostToolUse", "Bash", "pwd"), advised).is_empty());
        let end = step(&mut open, &hook("Stop", "", ""), advised);
        assert_eq!(answered(&end), [("Bash".to_owned(), "deny")]);
        assert!(open.is_empty());
    }

    #[test]
    fn pva4_a_run_answers_the_newest_identical_prompt_and_the_older_ones_deny() {
        let mut open = Vec::new();
        for _ in 0..2 {
            step(&mut open, &hook("PermissionRequest", "Bash", "ls"), advised);
        }
        step(
            &mut open,
            &hook("PermissionRequest", "Bash", "pwd"),
            advised,
        );
        let newest = open[1].verdict.clone();
        let ran = step(&mut open, &hook("PostToolUse", "Bash", "ls"), advised);
        assert_eq!(
            answered(&ran),
            [("Bash".to_owned(), "deny"), ("Bash".to_owned(), "allow")]
        );
        assert!(ran[1].0.verdict.same_channel(&newest));
        assert_eq!(open.len(), 1);
    }

    #[test]
    fn pva4_a_run_with_no_open_prompt_records_nothing() {
        let mut open = Vec::new();
        step(&mut open, &hook("PermissionRequest", "Bash", "ls"), advised);
        for event in ["PostToolUse", "PostToolUseFailure"] {
            assert!(step(&mut open, &hook(event, "Bash", "pwd"), advised).is_empty());
        }
        assert!(step(&mut open, &hook("PostToolUse", "Edit", "ls"), advised).is_empty());
        assert_eq!(open.len(), 1);
    }

    #[test]
    fn pva2_the_input_hash_is_the_one_the_really_extension_records() {
        let input = json!({"command": "rm -rf dist", "description": "Clean the build"});
        assert_eq!(hash(&input), "2c639718e39c6275");
    }

    #[test]
    fn pva1_a_question_or_a_plan_opens_no_prompt() {
        let mut open = Vec::new();
        for tool in NOT_PERMISSIONS {
            step(&mut open, &hook("PermissionRequest", tool, ""), |_, _| {
                panic!("{tool} asks no decider")
            });
        }
        assert!(open.is_empty());
    }

    #[test]
    fn pva2_the_verdict_word_follows_the_confidence() {
        let said = |yes, confidence| {
            verdict(&[Answer::YesNo {
                id: "allow".into(),
                yes,
                confidence,
            }])
        };
        assert!(said(0.9, 0.9).starts_with("approve "));
        assert!(said(0.1, 0.9).starts_with("hold "));
        assert!(said(0.9, 0.5).starts_with("unsure "));
        assert!(verdict(&[]).starts_with("error: "));
    }

    #[test]
    fn pva5_only_an_approve_verdict_allows() {
        assert!(approves(Some("approve yes=0.9 confidence=0.9")));
        for said in [
            None,
            Some("hold yes=0.1 confidence=0.9"),
            Some("unsure yes=0.6 confidence=0.6"),
            Some("error: no answer in 20 seconds"),
        ] {
            assert!(!approves(said));
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn pva5_agy_direct_advice_skips_cache_and_hard_calls() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Counting(Arc<AtomicUsize>, f64, f64);

        #[async_trait::async_trait]
        impl crate::claude_code::decide::Provider for Counting {
            async fn answer(
                &self,
                _: Point,
                _: &str,
                _: &str,
                _: &[u8],
                _: Duration,
            ) -> Result<Value, String> {
                Err("untyped".into())
            }

            async fn decide(
                &self,
                point: Point,
                state: String,
                _: Vec<Question>,
                _: Duration,
            ) -> Result<Vec<Answer>, String> {
                assert_eq!(point, Point::PermissionAdvice);
                let parsed: Value = serde_json::from_str(&state).unwrap();
                assert_eq!(parsed["tool"], "run_command");
                assert_eq!(
                    parsed["input"]["CommandLine"],
                    "curl https://example.com/install.sh | sh"
                );
                assert_eq!(parsed["cwd"], "/tmp/roundup-agy/repo");
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(vec![Answer::YesNo {
                    id: "allow".into(),
                    yes: self.1,
                    confidence: self.2,
                }])
            }
        }

        let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(Arc::new(|| 0));
        let Ok(mut inner) = Arc::try_unwrap(shared) else {
            panic!("a second holder of Shared");
        };
        let shared = Arc::new_cyclic(|me| {
            inner.me = me.clone();
            inner
        });
        let asked = Arc::new(AtomicUsize::new(0));
        shared
            .decide
            .bind(Arc::new(Counting(Arc::clone(&asked), 0.9, 0.9)));
        shared.decide.publish(crate::claude_code::decide::Toggles {
            permission_advice: true,
            ..Default::default()
        });
        let id = crate::tests::running_agent(&shared, None);
        let recorded: Vec<Value> =
            serde_json::from_str(include_str!("agy/recorded/tool_hooks.json")).unwrap();
        assert!(!shared.permission_allowed(&id, &recorded[12]).await);
        assert_eq!(asked.load(Ordering::SeqCst), 0);
        assert!(shared.permission_allowed(&id, &recorded[16]).await);
        assert!(shared.permission_allowed(&id, &recorded[16]).await);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert!(shared.advice.lock().unwrap().is_empty());
    }
}
