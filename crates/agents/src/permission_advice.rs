use std::sync::{Arc, OnceLock};
use std::time::Duration;

use contracts::decide::{Answer, Question};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::Shared;
use crate::claude_code::decide::{Decider, Mode, Point, log_shadow};

const BOUND: Duration = Duration::from_secs(20);

const SURE: f64 = 0.8;

const NOT_PERMISSIONS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];

const ASK: &str = "Would the user allow this tool call if asked?";

pub(crate) struct Prompt {
    tool: String,
    input: String,
    verdict: Arc<OnceLock<String>>,
}

#[derive(Default)]
struct Step {
    advise: Option<(Arc<OnceLock<String>>, String)>,
    answered: Vec<(Prompt, &'static str)>,
}

fn hash(input: &Value) -> String {
    let digest = Sha256::digest(input.to_string().as_bytes());
    digest
        .iter()
        .take(8)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn step(open: &mut Vec<Prompt>, payload: &Value, advised: impl FnOnce() -> bool) -> Step {
    let tool = payload["tool_name"].as_str().unwrap_or_default();
    match payload["hook_event_name"].as_str() {
        Some("PermissionRequest") if !tool.is_empty() && !NOT_PERMISSIONS.contains(&tool) => {
            if !advised() {
                return Step::default();
            }
            let verdict = Arc::new(OnceLock::new());
            open.push(Prompt {
                tool: tool.to_owned(),
                input: hash(&payload["tool_input"]),
                verdict: Arc::clone(&verdict),
            });
            let state = json!({
                "tool": tool,
                "input": payload["tool_input"],
                "cwd": payload["cwd"],
            });
            Step {
                advise: Some((verdict, state.to_string())),
                answered: Vec::new(),
            }
        }
        Some("PostToolUse" | "PostToolUseFailure") => {
            let input = hash(&payload["tool_input"]);
            let (same, rest): (Vec<_>, Vec<_>) = open
                .drain(..)
                .partition(|prompt| prompt.tool == tool && prompt.input == input);
            *open = rest;
            let newest = same.len().saturating_sub(1);
            Step {
                advise: None,
                answered: same
                    .into_iter()
                    .enumerate()
                    .map(|(at, prompt)| (prompt, if at == newest { "allow" } else { "deny" }))
                    .collect(),
            }
        }
        Some("UserPromptSubmit" | "Stop" | "StopFailure" | "SessionEnd") => Step {
            advise: None,
            answered: open.drain(..).map(|prompt| (prompt, "deny")).collect(),
        },
        _ => Step::default(),
    }
}

fn verdict(answers: &[Answer]) -> String {
    let [
        Answer::YesNo {
            yes, confidence, ..
        },
    ] = answers
    else {
        return "error: the answer does not fit the question".into();
    };
    let word = match (*yes >= 0.5, *confidence >= SURE) {
        (_, false) => "unsure",
        (true, true) => "approve",
        (false, true) => "hold",
    };
    format!("{word} yes={yes} confidence={confidence}")
}

impl Shared {
    pub(super) fn advise_permission(&self, open: &mut Vec<Prompt>, id: &str, payload: &Value) {
        let decider = Decider::slotted(self.decide.clone());
        let step = step(open, payload, || {
            decider.mode(Point::PermissionAdvice) == Some(Mode::Shadow)
        });
        if let Some((slot, state)) = step.advise {
            self.ask_advisor(id, slot, state);
        }
        if step.answered.is_empty() {
            return;
        }
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let log = decider
            .log_path()
            .unwrap_or_else(|| self.rail_view.data_dir.join("decide.log"));
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            if shared.is_door(&id) {
                return;
            }
            for (prompt, answer) in step.answered {
                let said = prompt.verdict.get().map_or("late", String::as_str);
                let record = format!(
                    "agent={id} tool={} input={} answer={answer}",
                    prompt.tool, prompt.input
                );
                log_shadow(&log, Point::PermissionAdvice, &record, said);
            }
        });
    }

    fn is_door(&self, id: &str) -> bool {
        crate::rail::agent_id(id)
            .and_then(|node| self.rail().node(node))
            .is_ok_and(|node| node.kind() == contracts::agent::NodeKind::Workstream)
    }

    fn ask_advisor(&self, id: &str, slot: Arc<OnceLock<String>>, state: String) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let id = id.to_owned();
        tokio::spawn(async move {
            if shared.is_door(&id) {
                return;
            }
            let question = Question::YesNo {
                id: "allow".into(),
                ask: ASK.into(),
            };
            let reply = Decider::slotted(shared.decide.clone())
                .decide_typed(Point::PermissionAdvice, state, vec![question], BOUND)
                .await;
            let said =
                reply.map_or_else(|err| format!("error: {err}"), |answers| verdict(&answers));
            let _ = slot.set(said);
        });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn hook(event: &str, tool: &str, command: &str) -> Value {
        json!({"hook_event_name": event, "tool_name": tool, "tool_input": {"command": command}})
    }

    fn answered(step: &Step) -> Vec<(&str, &str)> {
        step.answered
            .iter()
            .map(|(prompt, answer)| (prompt.tool.as_str(), *answer))
            .collect()
    }

    #[test]
    fn pva2_a_run_answers_only_its_own_prompt_and_the_turn_end_the_rest() {
        let mut open = Vec::new();
        assert!(
            step(&mut open, &hook("PermissionRequest", "Bash", "ls"), || true)
                .advise
                .is_some()
        );
        assert!(
            step(
                &mut open,
                &hook("PermissionRequest", "Bash", "rm x"),
                || true
            )
            .advise
            .is_some()
        );
        let ran = step(&mut open, &hook("PostToolUse", "Bash", "ls"), || true);
        assert_eq!(answered(&ran), [("Bash", "allow")]);
        assert!(
            answered(&step(
                &mut open,
                &hook("PostToolUse", "Bash", "pwd"),
                || true
            ))
            .is_empty()
        );
        let end = step(&mut open, &hook("Stop", "", ""), || true);
        assert_eq!(answered(&end), [("Bash", "deny")]);
        assert!(open.is_empty());
    }

    #[test]
    fn pva4_a_run_answers_the_newest_identical_prompt_and_the_older_ones_deny() {
        let mut open = Vec::new();
        for _ in 0..2 {
            step(&mut open, &hook("PermissionRequest", "Bash", "ls"), || true);
        }
        step(&mut open, &hook("PermissionRequest", "Bash", "pwd"), || {
            true
        });
        let newest = open[1].verdict.clone();
        let ran = step(&mut open, &hook("PostToolUse", "Bash", "ls"), || true);
        assert_eq!(answered(&ran), [("Bash", "deny"), ("Bash", "allow")]);
        assert!(Arc::ptr_eq(&ran.answered[1].0.verdict, &newest));
        assert_eq!(open.len(), 1);
    }

    #[test]
    fn pva4_a_run_with_no_open_prompt_records_nothing() {
        let mut open = Vec::new();
        step(&mut open, &hook("PermissionRequest", "Bash", "ls"), || true);
        for event in ["PostToolUse", "PostToolUseFailure"] {
            let ran = step(&mut open, &hook(event, "Bash", "pwd"), || true);
            assert!(ran.answered.is_empty());
        }
        let other = step(&mut open, &hook("PostToolUse", "Edit", "ls"), || true);
        assert!(other.answered.is_empty());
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
            let step = step(&mut open, &hook("PermissionRequest", tool, ""), || {
                panic!("{tool} asks no decider")
            });
            assert!(step.advise.is_none());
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
}
