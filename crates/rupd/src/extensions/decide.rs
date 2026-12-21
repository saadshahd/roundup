use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use agents::claude_code::{Point, Provider, Toggles};
use contracts::decide::{Answer, Question};
use contracts::extension::Capability;
use serde_json::{Value, json};

use super::child::Child;
use super::{Daemon, Host, Loaded};

pub(crate) struct Decides(pub(crate) Weak<Daemon>);

fn flag(set: &std::collections::BTreeMap<String, Value>, name: &str) -> bool {
    set.get(name) == Some(&Value::Bool(true))
}

fn point_name(point: Point) -> &'static str {
    match point {
        Point::StopJudge => "stopJudge",
        Point::Placement => "placement",
        Point::StartScreen => "startScreen",
        Point::ScreenAsk => "screenAsk",
        Point::PermissionAdvice => "permissionAdvice",
    }
}

fn toggles_of(set: &std::collections::BTreeMap<String, Value>) -> Toggles {
    Toggles {
        stop_judge: flag(set, "stopJudge"),
        placement: flag(set, "placement"),
        start_screen: flag(set, "startScreen"),
        stop_judge_shadow: flag(set, "stopJudgeShadow"),
        placement_shadow: flag(set, "placementShadow"),
        start_screen_shadow: flag(set, "startScreenShadow"),
        screen_ask: flag(set, "screenAsk"),
        screen_ask_shadow: flag(set, "screenAskShadow"),
        permission_advice: flag(set, "permissionAdvice"),
    }
}

fn decides(loaded: &Loaded) -> bool {
    loaded.granted.contains(&Capability::Decide) && !loaded.off && loaded.live.is_some()
}

impl Host {
    fn deciders(&self) -> Vec<(String, String, Arc<Child>, Toggles)> {
        let state = self.state.lock();
        state
            .loaded
            .iter()
            .filter(|(_, loaded)| decides(loaded))
            .filter_map(|(dir, loaded)| {
                let child = loaded.live.clone()?;
                Some((dir.clone(), loaded.name.clone(), child, loaded.toggles))
            })
            .collect()
    }

    pub(super) fn publish(&self, daemon: &Daemon) {
        let _one = self.publishing.lock();
        let dirs: Vec<String> = self
            .state
            .lock()
            .loaded
            .iter()
            .filter(|(_, loaded)| decides(loaded))
            .map(|(dir, _)| dir.clone())
            .collect();
        let read: Vec<(String, Toggles)> = dirs
            .into_iter()
            .map(|dir| {
                let toggles = daemon
                    .agents
                    .extension_state(&dir)
                    .map(|(_, set)| toggles_of(&set))
                    .unwrap_or_default();
                (dir, toggles)
            })
            .collect();
        let mut state = self.state.lock();
        for (dir, toggles) in read {
            if let Some(loaded) = state.loaded.get_mut(&dir) {
                loaded.toggles = toggles;
            }
        }
        let all: Vec<Toggles> = state
            .loaded
            .values()
            .filter(|loaded| decides(loaded))
            .map(|loaded| loaded.toggles)
            .collect();
        let any = |f: fn(&Toggles) -> bool| all.iter().any(f);
        daemon.agents.decide_slot().publish(Toggles {
            stop_judge: any(|t| t.stop_judge),
            placement: any(|t| t.placement),
            start_screen: any(|t| t.start_screen),
            stop_judge_shadow: any(|t| t.stop_judge_shadow),
            placement_shadow: any(|t| t.placement_shadow),
            start_screen_shadow: any(|t| t.start_screen_shadow),
            screen_ask: any(|t| t.screen_ask),
            screen_ask_shadow: any(|t| t.screen_ask_shadow),
            permission_advice: any(|t| t.permission_advice),
        });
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

fn questions(point: Point) -> Option<Vec<Question>> {
    match point {
        Point::StopJudge => Some(vec![Question::YesNo {
            id: "asks".into(),
            ask: "Does the message ask the user something the user must answer or decide before the work can go on?".into(),
        }]),
        Point::ScreenAsk => Some(vec![Question::YesNo {
            id: "asks".into(),
            ask: "Do the screen's last lines ask the user something the user must answer or decide before the work can go on?".into(),
        }]),
        Point::Placement | Point::StartScreen | Point::PermissionAdvice => None,
    }
}

fn asked_line(input: &str) -> String {
    let lines = input.lines().map(str::trim).filter(|line| !line.is_empty());
    let mut last = "";
    let mut question = "";
    for line in lines {
        last = line;
        if line.contains('?') {
            question = line;
        }
    }
    if question.is_empty() { last } else { question }.to_owned()
}

fn value_of(point: Point, input: &str, answers: &[Answer]) -> Result<Value, String> {
    match (point, answers) {
        (
            Point::StopJudge,
            [
                Answer::YesNo {
                    yes, confidence, ..
                },
            ],
        ) => {
            let question = if *yes >= 0.5 {
                asked_line(input)
            } else {
                String::new()
            };
            Ok(json!({"question": question, "confidence": confidence}))
        }
        (
            Point::ScreenAsk,
            [
                Answer::YesNo {
                    yes, confidence, ..
                },
            ],
        ) => Ok(json!({"asks": *yes >= 0.5, "confidence": confidence})),
        _ => Err("the answer does not fit the question".into()),
    }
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
        let questions = questions(point).ok_or("no typed question for this point")?;
        let state = String::from_utf8_lossy(input).into_owned();
        let answers = self.decide(point, state.clone(), questions, bound).await?;
        value_of(point, &state, &answers)
    }

    async fn decide(
        &self,
        point: Point,
        state: String,
        questions: Vec<Question>,
        bound: Duration,
    ) -> Result<Vec<Answer>, String> {
        let daemon = self.0.upgrade().ok_or("roundup is closing")?;
        let (dir, _, child, _) = daemon
            .extensions
            .deciders()
            .into_iter()
            .find(|(_, _, _, toggles)| toggles.on_or_shadow(point))
            .ok_or("no Extension granted decide is on for this point")?;
        let outcome = child
            .decide(point_name(point), state, questions, bound)
            .await;
        if let Err(cause) = &outcome {
            daemon.extensions.problem_of(&daemon, &dir, cause.clone());
        }
        outcome
    }

    fn log(&self) -> Option<PathBuf> {
        Some(self.0.upgrade()?.data_dir.join("decide.log"))
    }
}
