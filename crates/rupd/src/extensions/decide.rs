use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use agents::claude_code::{Point, Provider, Toggles};
use contracts::decide::{Answer, Question};
use contracts::extension::Capability;
use serde_json::{Value, json};

use super::child::Child;
use super::{Daemon, Host};

pub(crate) struct Decides(pub(crate) Weak<Daemon>);

fn flag(set: &std::collections::BTreeMap<String, Value>, name: &str) -> bool {
    set.get(name) == Some(&Value::Bool(true))
}

fn point_name(point: Point) -> &'static str {
    match point {
        Point::StopJudge => "stopJudge",
        Point::Placement => "placement",
        Point::StartScreen => "startScreen",
    }
}

impl Host {
    fn deciders(&self, daemon: &Daemon) -> Vec<(String, String, Arc<Child>, Toggles)> {
        let state = self.state.lock();
        state
            .loaded
            .iter()
            .filter(|(_, loaded)| loaded.granted.contains(&Capability::Decide) && !loaded.off)
            .filter_map(|(dir, loaded)| {
                let child = loaded.live.clone()?;
                let (_, set) = daemon.agents.extension_state(dir).ok()?;
                let toggles = Toggles {
                    stop_judge: flag(&set, "stopJudge"),
                    placement: flag(&set, "placement"),
                    start_screen: flag(&set, "startScreen"),
                    stop_judge_shadow: flag(&set, "stopJudgeShadow"),
                    placement_shadow: flag(&set, "placementShadow"),
                    start_screen_shadow: flag(&set, "startScreenShadow"),
                };
                Some((dir.clone(), loaded.name.clone(), child, toggles))
            })
            .collect()
    }

    pub(super) fn problem_of(&self, daemon: &Daemon, dir: &str, cause: String) {
        let name = self
            .state
            .lock()
            .loaded
            .get(dir)
            .map(|loaded| loaded.name.clone());
        if let Some(name) = name {
            self.problem(daemon, &name, cause);
        }
    }
}

#[derive(serde::Deserialize)]
struct Request {
    state: Value,
    sentences: Vec<String>,
}

fn questions(point: Point, sentences: &[String]) -> Option<Vec<Question>> {
    match point {
        Point::StopJudge => {
            let mut questions = vec![Question::YesNo {
                id: "asks".into(),
                ask: "Does the message ask the user something the user must answer or decide before the work can go on?".into(),
            }];
            if !sentences.is_empty() {
                let numbered: Vec<String> = sentences
                    .iter()
                    .enumerate()
                    .map(|(at, sentence)| format!("{}. {sentence}", at + 1))
                    .collect();
                questions.push(Question::Choice {
                    id: "pick".into(),
                    ask: format!("Which sentence is the question?\n{}", numbered.join("\n")),
                    options: (1..=sentences.len()).map(|at| at.to_string()).collect(),
                });
            }
            Some(questions)
        }
        Point::Placement | Point::StartScreen => None,
    }
}

fn picked(sentences: &[String], answers: &[Answer]) -> String {
    answers
        .iter()
        .find_map(|answer| match answer {
            Answer::Choice {
                id, probabilities, ..
            } if id == "pick" => probabilities
                .iter()
                .filter_map(|(option, p)| Some((option.parse::<usize>().ok()?, *p)))
                .filter(|(at, _)| (1..=sentences.len()).contains(at))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(at, _)| at),
            _ => None,
        })
        .or(Some(1))
        .and_then(|at| sentences.get(at - 1))
        .cloned()
        .unwrap_or_default()
}

fn value_of(point: Point, sentences: &[String], answers: &[Answer]) -> Result<Value, String> {
    let Some(Answer::YesNo {
        yes, confidence, ..
    }) = answers.iter().find(|answer| answer.id() == "asks")
    else {
        return Err("the answer does not fit the question".into());
    };
    if point != Point::StopJudge {
        return Err("the answer does not fit the question".into());
    }
    let asks = *yes >= 0.5;
    let question = if asks {
        picked(sentences, answers)
    } else {
        String::new()
    };
    Ok(json!({"question": question, "asks": asks, "confidence": confidence}))
}

#[async_trait::async_trait]
impl Provider for Decides {
    async fn answer(
        &self,
        point: Point,
        _system: &str,
        _schema: &str,
        input: &[u8],
        bound: Duration,
    ) -> Result<Value, String> {
        let daemon = self.0.upgrade().ok_or("roundup is closing")?;
        let request: Request =
            serde_json::from_slice(input).map_err(|e| format!("no decide request: {e}"))?;
        let questions =
            questions(point, &request.sentences).ok_or("no typed question for this point")?;
        let (dir, _, child, _) = daemon
            .extensions
            .deciders(&daemon)
            .into_iter()
            .find(|(_, _, _, toggles)| toggles.on_or_shadow(point))
            .ok_or("no Extension granted decide is on for this point")?;
        let state = match &request.state {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let outcome = child
            .decide(point_name(point), state, questions, bound)
            .await
            .and_then(|answers| value_of(point, &request.sentences, &answers));
        if let Err(cause) = &outcome {
            daemon.extensions.problem_of(&daemon, &dir, cause.clone());
        }
        outcome
    }

    fn toggles(&self) -> Option<Toggles> {
        let daemon = self.0.upgrade()?;
        let all = daemon.extensions.deciders(&daemon);
        let any = |f: fn(&Toggles) -> bool| all.iter().any(|(_, _, _, t)| f(t));
        Some(Toggles {
            stop_judge: any(|t| t.stop_judge),
            placement: any(|t| t.placement),
            start_screen: any(|t| t.start_screen),
            stop_judge_shadow: any(|t| t.stop_judge_shadow),
            placement_shadow: any(|t| t.placement_shadow),
            start_screen_shadow: any(|t| t.start_screen_shadow),
        })
    }

    fn log(&self) -> Option<PathBuf> {
        Some(self.0.upgrade()?.data_dir.join("decide.log"))
    }
}
