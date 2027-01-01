use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use agents::claude_code::{Point, Provider, Toggles, log_beside};
use contracts::Actor;
use contracts::EventData;
use contracts::decide::{Answer, Question};
use contracts::extension::{Capability, DecideVerdict, LastAnswer};
use serde_json::{Value, json};

use super::child::Child;
use super::store::Store;
use super::{Daemon, Host, Loaded, settings};

pub(crate) struct Decides(pub(crate) Weak<Daemon>);

fn flag(set: &std::collections::BTreeMap<String, Value>, name: &str) -> bool {
    set.get(name) == Some(&Value::Bool(true))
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

fn write_answer(store: Option<&Store>, dir: &str, answer: &LastAnswer) {
    if let Some(Err(err)) = store.map(|store| store.keep_answer(dir, answer)) {
        log::warn!("extension answer not kept: {err}");
    }
}

fn decides(loaded: &Loaded) -> bool {
    loaded.granted.contains(&Capability::Decide) && !loaded.off && loaded.live.is_some()
}

impl Host {
    pub(super) fn deciders(&self) -> Vec<(String, String, Arc<Child>, Toggles)> {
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
        let dirs: Vec<_> = self
            .state
            .lock()
            .loaded
            .iter()
            .filter(|(_, loaded)| decides(loaded))
            .map(|(dir, loaded)| (dir.clone(), loaded.settings.clone()))
            .collect();
        let read: Vec<(String, Toggles)> = dirs
            .into_iter()
            .map(|(dir, declared)| {
                let toggles = self
                    .state_of(daemon, &dir)
                    .map(|(_, saved)| toggles_of(&settings::over_defaults(&declared, saved)))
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

    fn keep_answer(
        &self,
        dir: &str,
        child: &Arc<Child>,
        point: Point,
        outcome: &Result<Vec<Answer>, String>,
        took: Duration,
    ) {
        let store = self.store.lock();
        let mut state = self.state.lock();
        let Some(loaded) = state.loaded.get_mut(dir).filter(|loaded| {
            loaded
                .live
                .as_ref()
                .is_none_or(|live| Arc::ptr_eq(live, child))
        }) else {
            return;
        };
        let at = provenance::now_ms();
        let label = loaded
            .settings
            .iter()
            .find(|decl| decl.name == point.name())
            .map_or_else(|| point.name().to_owned(), |decl| decl.label.clone());
        let verdict = outcome.as_ref().map_err(Clone::clone).and_then(|answers| {
            if point == Point::Placement {
                Ok(DecideVerdict::Unsure)
            } else {
                point.verdict(answers)
            }
        });
        loaded.last_answer = match verdict {
            Ok(verdict) => LastAnswer::Answered {
                at,
                point: label,
                verdict,
                ms: u32::try_from(took.as_millis()).unwrap_or(u32::MAX),
            },
            Err(cause) => LastAnswer::Failed {
                at,
                point: label,
                cause,
            },
        };
        write_answer(store.as_ref(), dir, &loaded.last_answer);
    }

    pub(super) fn save_answer(&self, dir: &str) {
        let store = self.store.lock();
        if let Some(loaded) = self.state.lock().loaded.get(dir) {
            write_answer(store.as_ref(), dir, &loaded.last_answer);
        }
    }

    pub(super) fn last_answer(&self, dir: &str) -> Option<LastAnswer> {
        self.state
            .lock()
            .loaded
            .get(dir)
            .filter(|loaded| loaded.granted.contains(&Capability::Decide) && !loaded.off)
            .map(|loaded| loaded.last_answer.clone())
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

fn spans_of(input: &str) -> Option<Vec<Value>> {
    let parsed: Value = serde_json::from_str(input).ok()?;
    parsed.get("questions")?.as_array().cloned()
}

fn options_of(span: &Value) -> Vec<String> {
    span.get("choice")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .filter_map(|each| each.get("id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn placement_questions(input: &str) -> Option<Vec<Question>> {
    let spans = spans_of(input)?;
    let mut out = Vec::new();
    for span in &spans {
        let id = span.get("id")?.as_str()?;
        let text = span.get("text")?.as_str()?;
        let options = options_of(span);
        out.push(Question::Choice {
            id: id.to_owned(),
            ask: format!("Which Workstream fits this span best?\n{text}"),
            options,
        });
        out.push(Question::YesNo {
            id: format!("{id}:fit"),
            ask: format!(
                "{}\n{text}",
                span.get("yesno")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            ),
        });
    }
    (!out.is_empty()).then_some(out)
}

fn placement_value(input: &str, answers: &[Answer]) -> Result<Value, String> {
    let spans = spans_of(input).ok_or("the answer does not fit the question")?;
    let mut out = Vec::new();
    for span in &spans {
        let Some(id) = span.get("id").and_then(Value::as_str) else {
            continue;
        };
        let options = options_of(span);
        let fit = answers.iter().find_map(|each| match each {
            Answer::YesNo { id: at, yes, .. } if *at == format!("{id}:fit") => Some(*yes),
            _ => None,
        });
        let picks = answers.iter().find_map(|each| match each {
            Answer::Choice {
                id: at,
                probabilities,
                ..
            } if at == id => Some(probabilities),
            _ => None,
        });
        let (Some(fit), Some(picks)) = (fit, picks) else {
            continue;
        };
        if picks.keys().any(|key| !options.contains(key)) {
            continue;
        }
        let probabilities: Vec<f64> = options
            .iter()
            .map(|option| picks.get(option).copied().unwrap_or(0.0))
            .collect();
        out.push(json!({"id": id, "confidence": fit, "probabilities": probabilities}));
    }
    Ok(json!({"answers": out}))
}

fn questions(point: Point, input: &str) -> Option<Vec<Question>> {
    match point {
        Point::Placement => placement_questions(input),
        Point::StopJudge => Some(vec![Question::YesNo {
            id: "asks".into(),
            ask: "Does the message ask the user something the user must answer or decide before the work can go on?".into(),
        }]),
        Point::ScreenAsk => Some(vec![Question::YesNo {
            id: "asks".into(),
            ask: "Do the screen's last lines ask the user something the user must answer or decide before the work can go on?".into(),
        }]),
        Point::StartScreen | Point::PermissionAdvice => None,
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
        (Point::Placement, _) => placement_value(input, answers),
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
        let state = String::from_utf8_lossy(input).into_owned();
        let questions = questions(point, &state).ok_or("no typed question for this point")?;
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
        let (dir, _, child, toggles) = daemon
            .extensions
            .deciders()
            .into_iter()
            .find(|(_, _, _, toggles)| toggles.on_or_shadow(point))
            .ok_or("no Extension granted decide is on for this point")?;
        let asked = tokio::spawn(async move {
            let started = std::time::Instant::now();
            let outcome = child.decide(point.name(), state, questions, bound).await;
            let fixable = outcome.as_ref().err().is_some_and(|failed| failed.fixable);
            let outcome = outcome.map_err(|failed| failed.cause);
            daemon
                .extensions
                .keep_answer(&dir, &child, point, &outcome, started.elapsed());
            daemon
                .bus
                .emit(Actor::daemon(), EventData::ExtensionAnswered);
            if let Err(cause) = &outcome {
                if fixable {
                    daemon.extensions.problem_of(&daemon, &dir, cause.clone());
                } else if toggles.on(point) {
                    let word = if cause.contains("no answer in") {
                        "late"
                    } else {
                        "error"
                    };
                    log_beside(
                        &daemon.data_dir.join("decide.log"),
                        point,
                        "-",
                        &format!("{word} {cause}"),
                    );
                }
            }
            outcome
        });
        asked.await.map_err(|err| err.to_string())?
    }

    fn log(&self) -> Option<PathBuf> {
        Some(self.0.upgrade()?.data_dir.join("decide.log"))
    }
}
