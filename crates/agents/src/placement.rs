use async_trait::async_trait;
use contracts::{
    Kind,
    agent::{NodeKind, Order, RailNode},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Destination {
    Routed {
        workstream: String,
    },
    New {
        title: String,
    },
    Unclear {
        question: String,
        candidates: Vec<String>,
    },
    Extension {
        extension: String,
    },
}

impl AskPart {
    pub fn new(text: impl Into<String>, destination: Destination) -> Self {
        Self {
            text: text.into(),
            project: None,
            destination,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AskPart {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(flatten)]
    pub destination: Destination,
}

#[derive(Clone, Debug, Serialize)]
pub struct EarlierAsk {
    pub at: i64,
    pub parts: Vec<AskPart>,
}

#[derive(Clone, Debug, Serialize)]
struct Workstream {
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    id: String,
    name: String,
    title: Option<String>,
    ask: Option<String>,
    question: Option<String>,
    status: Option<Kind>,
}

#[derive(Clone, Debug, Serialize)]
struct ModeOffer {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Request {
    pub text: String,
    earlier: Vec<EarlierAsk>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    projects: Vec<String>,
    workstreams: Vec<Workstream>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    modes: Vec<ModeOffer>,
}

impl Request {
    #[must_use]
    pub fn with_modes(mut self, modes: &[(String, String)]) -> Self {
        self.modes = modes
            .iter()
            .map(|(id, name)| ModeOffer {
                id: id.clone(),
                name: name.clone(),
            })
            .collect();
        self
    }

    pub fn new(text: String, earlier: Vec<EarlierAsk>, rail: Vec<RailNode>) -> Self {
        Self::across(text, earlier, vec![(None, rail)], None)
    }

    pub fn across(
        text: String,
        mut earlier: Vec<EarlierAsk>,
        projects: Vec<(Option<String>, Vec<RailNode>)>,
        fixed: Option<&str>,
    ) -> Self {
        earlier.sort_by_key(|ask| std::cmp::Reverse(ask.at));
        earlier.truncate(5);
        let projects: Vec<_> = projects
            .into_iter()
            .filter(|(project, _)| fixed.is_none_or(|fixed| project.as_deref() == Some(fixed)))
            .collect();
        let names = projects
            .iter()
            .filter_map(|(project, _)| project.clone())
            .collect();
        let workstreams = projects
            .into_iter()
            .flat_map(|(project, rail)| rail.into_iter().map(move |node| (project.clone(), node)))
            .filter(|(_, node)| node.kind() == NodeKind::Workstream)
            .map(|(project, node)| {
                let status = node.status().map(|status| status.kind);
                let (title, ask, question) = match node.work() {
                    Some(Order::Work { title, ask, .. }) => (title, Some(ask), None),
                    Some(Order::Clarification { question }) => (None, None, Some(question)),
                    None => (None, None, None),
                };
                Workstream {
                    project,
                    id: node.base.id,
                    name: node.base.name,
                    title,
                    ask,
                    question,
                    status,
                }
            })
            .collect();
        Self {
            text,
            earlier,
            projects: names,
            workstreams,
            modes: Vec::new(),
        }
    }
}

const FIT_QUESTION: &str = "Does any of these Workstreams fit this span?";
const MOST_SPANS: usize = 5;

impl Request {
    #[must_use]
    pub fn spans(&self) -> Vec<&str> {
        let mut spans = Vec::new();
        let (mut start, mut end, mut at) = (None, 0, 0);
        for line in self.text.split_inclusive('\n') {
            if line.trim().is_empty() {
                if let Some(from) = start.take() {
                    spans.extend(self.text.get(from..end));
                }
            } else {
                start.get_or_insert(at);
                end = at + line.trim_end_matches(['\n', '\r']).len();
            }
            at += line.len();
        }
        if let Some(from) = start {
            spans.extend(self.text.get(from..end));
        }
        if spans.is_empty() || spans.len() > MOST_SPANS {
            vec![self.text.as_str()]
        } else {
            spans
        }
    }

    #[must_use]
    pub fn decide_input(&self) -> serde_json::Value {
        let options: Vec<_> = self
            .workstreams
            .iter()
            .enumerate()
            .map(|(index, stream)| {
                serde_json::json!({
                    "n": index + 1,
                    "id": stream.id,
                    "name": stream.name,
                    "title": stream.title,
                    "status": stream.status,
                })
            })
            .collect();
        let questions: Vec<_> = self
            .spans()
            .into_iter()
            .enumerate()
            .map(|(index, span)| {
                serde_json::json!({
                    "id": format!("span{index}"),
                    "text": span,
                    "choice": options,
                    "yesno": FIT_QUESTION,
                })
            })
            .collect();
        serde_json::json!({ "questions": questions })
    }

    pub fn decided(&self, id: &str, answer: &serde_json::Value) -> Result<Vec<AskPart>, String> {
        let Some(answers) = answer.get("answers").and_then(serde_json::Value::as_array) else {
            return Ok(self.unclear_each(id, "malformed answer"));
        };
        let mut logged = false;
        Ok(self
            .spans()
            .into_iter()
            .enumerate()
            .map(|(index, span)| {
                let key = format!("span{index}");
                let mine = answers
                    .iter()
                    .find(|each| each.get("id").and_then(serde_json::Value::as_str) == Some(&key));
                let destination = self.judge(span, mine).unwrap_or_else(|cause| {
                    if !logged {
                        logged = true;
                        log::warn!("agents: Ask {id}: {cause}");
                    }
                    Destination::Unclear {
                        question: format!("Couldn't place this: {cause}"),
                        candidates: vec![],
                    }
                });
                AskPart::new(span, destination)
            })
            .collect())
    }

    #[must_use]
    pub fn unclear_each(&self, id: &str, cause: &str) -> Vec<AskPart> {
        log::warn!("agents: Ask {id}: {cause}");
        self.spans()
            .into_iter()
            .map(|span| {
                AskPart::new(
                    span,
                    Destination::Unclear {
                        question: format!("Couldn't place this: {cause}"),
                        candidates: vec![],
                    },
                )
            })
            .collect()
    }

    fn judge(&self, span: &str, answer: Option<&serde_json::Value>) -> Result<Destination, String> {
        let answer = answer.ok_or("no answer for the span")?;
        let confidence = answer
            .get("confidence")
            .and_then(serde_json::Value::as_f64)
            .filter(|value| (0.0..=1.0).contains(value))
            .ok_or("answer holds no confidence")?;
        if confidence <= 0.2 {
            let title = crate::cut_title(span.to_string());
            Order::Work {
                title: Some(title.clone()),
                ask: "placement".into(),
                done: None,
                limits: vec![],
            }
            .validate()?;
            if self.projects.len() > 1 {
                return Err("no project for a new workstream".into());
            }
            return Ok(Destination::New { title });
        }
        if confidence < 0.8 {
            return Err(format!("confidence {confidence} is between 0.2 and 0.8"));
        }
        let picks: Vec<f64> = answer
            .get("probabilities")
            .and_then(serde_json::Value::as_array)
            .ok_or("answer holds no pick")?
            .iter()
            .map(|each| each.as_f64().filter(|p| (0.0..=1.0).contains(p)))
            .collect::<Option<_>>()
            .ok_or("malformed pick")?;
        if picks.len() != self.workstreams.len() {
            return Err("pick outside the choice".into());
        }
        let (best, chance) = picks
            .iter()
            .copied()
            .enumerate()
            .fold(
                (0, 0.0),
                |top, each| if each.1 > top.1 { each } else { top },
            );
        match self.workstreams.get(best) {
            Some(stream) if chance >= 0.8 => Ok(Destination::Routed {
                workstream: stream.id.clone(),
            }),
            _ => Err(format!("pick probability {chance} is below 0.8")),
        }
    }
}

#[async_trait]
pub trait Placement: Send + Sync {
    async fn call(&self, id: &str, request: &Request) -> Result<Vec<AskPart>, String>;
}

pub async fn place(
    placement: &dyn Placement,
    id: &str,
    request: &Request,
    log: impl FnOnce(&str, &str),
) -> Vec<AskPart> {
    match placement
        .call(id, request)
        .await
        .and_then(|parts| parse_parts(parts, request))
    {
        Ok(parts) => parts,
        Err(cause) => {
            log(id, &cause);
            vec![AskPart {
                project: None,
                text: request.text.clone(),
                destination: Destination::Unclear {
                    question: format!("Couldn't place this: {cause}"),
                    candidates: vec![],
                },
            }]
        }
    }
}

fn parse_parts(mut parts: Vec<AskPart>, request: &Request) -> Result<Vec<AskPart>, String> {
    if parts.is_empty() {
        return Err("empty parts".into());
    }
    let known = |id: &str| request.workstreams.iter().any(|stream| stream.id == id);
    if parts.iter().any(|part| part.text.is_empty()) {
        return Err("empty span".into());
    }
    if parts.iter().map(|part| part.text.len()).sum::<usize>() > request.text.len() {
        return Err("overlapping spans".into());
    }
    let mut remaining = 65_536usize;
    let mut placed: Vec<(std::ops::Range<usize>, usize)> = Vec::new();
    let mut from = 0;
    while let Some(part) = parts.get(placed.len()) {
        let tail = request.text.get(from..).ok_or("span search offset")?;
        let mut found = None;
        for (offset, first) in tail.char_indices() {
            remaining = remaining.checked_sub(1).ok_or("span search exhausted")?;
            let start = from + offset;
            let candidate = start..start + part.text.len();
            if tail
                .get(offset..)
                .is_some_and(|rest| rest.starts_with(&part.text))
                && placed
                    .iter()
                    .all(|(used, _)| candidate.end <= used.start || used.end <= candidate.start)
            {
                found = Some((candidate, start + first.len_utf8()));
                break;
            }
        }
        match found {
            Some(span) => {
                placed.push(span);
                from = 0;
            }
            None => match placed.pop() {
                Some((_, resume)) => from = resume,
                None => return Err("not a verbatim non-overlapping span".into()),
            },
        }
    }
    for part in &mut parts {
        let project = part.project.as_deref();
        if let Some(name) = project
            && !request.projects.iter().any(|each| each == name)
        {
            return Err("unknown project".into());
        }
        match &mut part.destination {
            Destination::Routed { workstream } if !known(workstream) => {
                return Err("unknown workstream".into());
            }
            Destination::Routed { workstream } => {
                let owner = request
                    .workstreams
                    .iter()
                    .find(|stream| &stream.id == workstream)
                    .and_then(|stream| stream.project.as_deref());
                if project.is_some() && project != owner {
                    return Err("workstream is not in that project".into());
                }
            }
            Destination::New { .. } if project.is_none() && request.projects.len() > 1 => {
                return Err("no project for a new workstream".into());
            }
            Destination::New { title } => {
                *title = crate::cut_title(std::mem::take(title));
                Order::Work {
                    title: Some(title.clone()),
                    ask: "placement".into(),
                    done: None,
                    limits: vec![],
                }
                .validate()?;
            }
            Destination::Extension { extension } => {
                if !request.modes.iter().any(|mode| &mode.id == extension) {
                    return Err("unknown extension".into());
                }
            }
            Destination::Unclear { candidates, .. } => {
                if candidates.len() > 3 {
                    return Err("over three candidates".into());
                }
                if candidates.iter().any(|id| !known(id)) {
                    return Err("unknown candidate".into());
                }
            }
        }
    }
    Ok(parts)
}

#[derive(Clone, Debug, Serialize)]
pub struct GuessRequest {
    pub earlier: Vec<String>,
    pub workstreams: Vec<GuessWorkstream>,
}

#[derive(Clone, Debug, Serialize)]
pub struct GuessWorkstream {
    pub name: String,
    pub status: Option<Kind>,
}

impl GuessRequest {
    pub fn new(earlier: Vec<String>, rail: Vec<RailNode>) -> Self {
        Self {
            earlier: earlier.into_iter().take(5).collect(),
            workstreams: rail
                .into_iter()
                .filter(|node| node.kind() == NodeKind::Workstream)
                .map(|node| GuessWorkstream {
                    status: node.status().map(|status| status.kind),
                    name: node.base.name,
                })
                .collect(),
        }
    }
}

#[async_trait]
pub trait Guess: Send + Sync {
    async fn call(&self, request: &GuessRequest) -> Result<String, String>;
}
