use async_trait::async_trait;
use contracts::decide::{Answer, Question};
use contracts::extension::DecideVerdict;
use contracts::{Actor, Kind};
use rpc::code;
use std::sync::Arc;
use std::time::Duration;

use crate::claude_code::decide::{Mode, log_beside};
use crate::claude_code::{Decider, Point};
use crate::{Observation, Shared};

pub(crate) const MODEL_BOUND: Duration = Duration::from_secs(20);

const MAX_LABEL: usize = 120;

const ASKS_LABEL: &str = "asks: ";

const IDLE_UNREAD: &str = "its stop stays idle, unread by the model";

const ASKS_UNREAD: &str = "its unsure stop shows needs-you, unread by the model";

pub(crate) fn label(question: &str) -> String {
    format!("{ASKS_LABEL}{question}")
}

pub(crate) fn readable(question: &str) -> Option<String> {
    let line = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if !line.chars().any(char::is_alphabetic) {
        return None;
    }
    if serde_json::from_str::<serde_json::Value>(&line).is_ok_and(|json| !json.is_string()) {
        return None;
    }
    Some(cut(&line))
}

pub(crate) fn question(label: &str) -> &str {
    label.strip_prefix(ASKS_LABEL).unwrap_or(label)
}

pub(crate) fn readable_label(label: &str) -> bool {
    readable(label.strip_prefix(ASKS_LABEL).unwrap_or(label)).is_some()
}

#[must_use]
pub fn stop_asks(kind: Kind, label: &str) -> bool {
    kind == Kind::NeedsYou && label.starts_with(ASKS_LABEL)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Asks(String),
    Reports,
    Unclear,
}

#[async_trait]
pub trait StopModel: Send + Sync {
    async fn question(&self, text: &str) -> Result<Option<String>, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnclearStop {
    pub(crate) turn: String,
    pub(crate) started: i64,
    pub(crate) text: String,
    pub(crate) event: String,
    pub(crate) background_work: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct StopFacts {
    hook_event: String,
    tool: Option<String>,
    background_work: bool,
    closing: String,
}

struct DecideRequest {
    state: String,
    questions: Vec<Question>,
    sentences: Vec<String>,
}

const ASKS_ID: &str = "asks";
const CHOICE_ID: &str = "question";

fn build_decide_request(text: &str, facts: &StopFacts) -> DecideRequest {
    let sentences = question_sentences(text);
    let mut questions = vec![Question::YesNo {
        id: ASKS_ID.into(),
        ask: "Does the last message ask the user something?".into(),
    }];
    if !sentences.is_empty() {
        let options = sentences
            .iter()
            .enumerate()
            .map(|(index, item)| format!("{}. {item}", index + 1))
            .collect();
        questions.push(Question::Choice {
            id: CHOICE_ID.into(),
            ask: "Which question sentence asks the user?".into(),
            options,
        });
    }
    let state = serde_json::to_string(facts).unwrap_or_else(|_| "{}".into());
    DecideRequest {
        state,
        questions,
        sentences,
    }
}

fn question_sentences(text: &str) -> Vec<String> {
    let tail = without_inline_code(&closing(model_input(text)));
    let mut found = Vec::new();
    let mut start = 0;
    let bytes = tail.as_bytes();
    for (at, ch) in tail.char_indices() {
        let next = at + ch.len_utf8();
        let boundary = if ch == '\n' {
            true
        } else if matches!(ch, '.' | '!' | '?') {
            let rest = tail.get(next..).unwrap_or("");
            let after_close = rest.trim_start_matches(['"', '\'', ')', ']', '*', '_', '>']);
            after_close.is_empty() || after_close.starts_with(char::is_whitespace)
        } else {
            false
        };
        if boundary {
            let end = if ch == '\n' {
                at
            } else {
                let mut end = next;
                while let Some(&b) = bytes.get(end) {
                    if matches!(b, b'"' | b'\'' | b')' | b']' | b'*' | b'_' | b'>') {
                        end += 1;
                    } else {
                        break;
                    }
                }
                end
            };
            if let Some(candidate) = clean_question_sentence(tail.get(start..end).unwrap_or("")) {
                found.push(candidate);
            }
            start = end;
        }
    }
    if start < tail.len()
        && let Some(candidate) = clean_question_sentence(tail.get(start..).unwrap_or(""))
    {
        found.push(candidate);
    }
    found
}

fn clean_question_sentence(raw: &str) -> Option<String> {
    let trimmed = strip_list_prefix(raw.trim())
        .trim_matches(|mark: char| mark.is_whitespace() || "-*#>_\"'".contains(mark))
        .trim_end_matches(['"', '\'', ')', ']', '*', '_', '>'])
        .trim();
    if !trimmed.ends_with('?') {
        return None;
    }
    if trimmed
        .split_whitespace()
        .last()
        .is_some_and(|word| word.starts_with("http://") || word.starts_with("https://"))
    {
        return None;
    }
    let normalized = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    readable(&normalized).map(|_| normalized)
}

fn strip_list_prefix(line: &str) -> &str {
    let line = line.trim_start();
    if let Some(rest) = line.strip_prefix(['-', '*', '•']) {
        return rest.trim_start();
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0
        && let Some(rest) = line.get(digits..)
        && let Some(after) = rest.strip_prefix(['.', ')'])
    {
        return after.trim_start();
    }
    line
}

pub(crate) fn leaning(answers: &[Answer]) -> Result<(DecideVerdict, f64), String> {
    let mut yes_no = None;
    for answer in answers {
        if answer.id() == ASKS_ID {
            if yes_no.is_some() {
                return Err("duplicate yes/no answer".into());
            }
            match answer {
                Answer::YesNo {
                    yes, confidence, ..
                } => yes_no = Some((*yes, *confidence)),
                _ => return Err("malformed yes/no answer".into()),
            }
        }
    }
    let Some((yes, confidence)) = yes_no else {
        return Err("missing yes/no answer".into());
    };
    if !yes.is_finite()
        || !(0.0..=1.0).contains(&yes)
        || !confidence.is_finite()
        || !(0.0..=1.0).contains(&confidence)
    {
        return Err("invalid yes/no confidence".into());
    }
    if confidence > 0.2 && confidence < 0.8 {
        return Ok((DecideVerdict::Unsure, confidence));
    }
    if (confidence >= 0.8) != (yes >= 0.5) {
        return Err(format!("yes {yes} and confidence {confidence} disagree"));
    }
    let verdict = if confidence <= 0.2 {
        DecideVerdict::Reports
    } else {
        DecideVerdict::Asks
    };
    Ok((verdict, confidence))
}

#[derive(Clone, Debug, PartialEq)]
enum Reading {
    Asks(String),
    Reports,
    Unsure(f64),
}

impl Reading {
    fn of(question: Option<String>) -> Result<Self, String> {
        match question {
            Some(question) => readable(&question)
                .map(Self::Asks)
                .ok_or_else(|| "answer is no question".into()),
            None => Ok(Self::Reports),
        }
    }
}

fn first_words(sentences: &[String], text: &str) -> Option<String> {
    match sentences.first() {
        Some(first) => Some(first.clone()),
        None => readable(&sentence(&without_inline_code(&closing(model_input(text))))),
    }
}

fn resolve_decide_answer(
    answers: &[Answer],
    sentences: &[String],
    text: &str,
) -> Result<Reading, String> {
    match leaning(answers)? {
        (DecideVerdict::Unsure, confidence) => return Ok(Reading::Unsure(confidence)),
        (DecideVerdict::Reports, _) => return Ok(Reading::Reports),
        _ => {}
    }
    let mut choice_answer = None;
    for answer in answers {
        if answer.id() == CHOICE_ID {
            if choice_answer.is_some() {
                return Err("duplicate choice answer".into());
            }
            match answer {
                Answer::Choice {
                    probabilities,
                    confidence,
                    ..
                } => {
                    if !confidence.is_finite() || !(0.0..=1.0).contains(confidence) {
                        return Err("invalid choice confidence".into());
                    }
                    choice_answer = Some(probabilities);
                }
                _ => return Err("malformed choice answer".into()),
            }
        }
    }
    Reading::of(
        choice_answer
            .and_then(|probabilities| pick_choice_sentence(probabilities, sentences))
            .or_else(|| first_words(sentences, text)),
    )
}

fn pick_choice_sentence(
    probabilities: &std::collections::BTreeMap<String, f64>,
    sentences: &[String],
) -> Option<String> {
    let mut best: Option<(&str, f64)> = None;
    for (key, &prob) in probabilities {
        if !prob.is_finite() || prob <= 0.0 || prob > 1.0 {
            continue;
        }
        if best.is_none_or(|(_, current)| prob > current) {
            best = Some((key.as_str(), prob));
        }
    }
    let (winner, _) = best?;
    for (index, item) in sentences.iter().enumerate() {
        let numbered = format!("{}. {item}", index + 1);
        if winner == numbered {
            return Some(item.clone());
        }
    }
    let index = winner.parse::<usize>().ok()?.checked_sub(1)?;
    sentences.get(index).cloned()
}

fn outcome(answer: &Result<Reading, String>) -> &'static str {
    match answer {
        Ok(Reading::Asks(_)) => "asks",
        Ok(Reading::Reports) => "reports",
        Ok(Reading::Unsure(_)) => "middle",
        Err(cause) if cause.contains("no answer in") => "late",
        Err(_) => "error",
    }
}

impl Shared {
    pub(super) fn judge_stop(
        &self,
        id: &str,
        attempt: &str,
        stop: &Arc<UnclearStop>,
        tool_call: Option<&crate::claude_code::toolcall::Tracked>,
    ) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let tool = tool_call
            .filter(|tracked| tracked.call.state == contracts::agent::ToolCallState::Running)
            .map(|tracked| tracked.call.tool.clone());
        let (id, attempt, stop) = (id.to_owned(), attempt.to_owned(), Arc::clone(stop));
        tokio::spawn(async move {
            let decider = Decider::slotted(shared.decide.clone());
            let built_in = || async {
                let call = || async {
                    tokio::time::timeout(MODEL_BOUND, shared.events.stop_model.question(&stop.text))
                        .await
                        .unwrap_or_else(|_| {
                            Err(format!("no answer in {} seconds", MODEL_BOUND.as_secs()))
                        })
                };
                match call().await {
                    Err(_) => call().await,
                    answer => answer,
                }
                .and_then(Reading::of)
            };
            let answer = match decider.mode(Point::StopJudge) {
                Some(mode) => {
                    let facts = StopFacts {
                        hook_event: stop.event.clone(),
                        tool,
                        background_work: stop.background_work,
                        closing: closing(model_input(&stop.text)),
                    };
                    let request = build_decide_request(&stop.text, &facts);
                    let provider = async {
                        decider
                            .decide_typed(
                                Point::StopJudge,
                                request.state,
                                request.questions,
                                MODEL_BOUND,
                            )
                            .await
                            .and_then(|answers| {
                                resolve_decide_answer(&answers, &request.sentences, &stop.text)
                            })
                    };
                    let log = |built_in, provider: &str| {
                        let path = decider
                            .log_path()
                            .unwrap_or_else(|| shared.rail_view.data_dir.join("decide.log"));
                        log_beside(&path, Point::StopJudge, outcome(built_in), provider);
                    };
                    match mode {
                        Mode::On => match provider.await {
                            Ok(Reading::Unsure(confidence)) => {
                                let built_in = built_in().await;
                                log(&built_in, &format!("middle confidence={confidence}"));
                                built_in.or_else(|cause| {
                                    let words = first_words(&request.sentences, &stop.text)
                                        .and_then(|words| readable(&words))
                                        .ok_or_else(|| cause.clone())?;
                                    shared.log_stop_failure(&id, ASKS_UNREAD, &cause);
                                    Ok(Reading::Asks(words))
                                })
                            }
                            settled => settled,
                        },
                        Mode::Shadow => {
                            let (provider, built_in) = tokio::join!(provider, built_in());
                            log(&built_in, outcome(&provider));
                            built_in
                        }
                    }
                }
                None => built_in().await,
            };
            let question = match answer {
                Ok(Reading::Asks(question)) => question,
                Ok(Reading::Reports | Reading::Unsure(_)) => return,
                Err(err) => return shared.log_stop_failure(&id, IDLE_UNREAD, &err),
            };
            let judged = Observation::Judged {
                turn: stop.turn.clone(),
                started: stop.started,
                question,
            };
            if let Err(err) = shared.observe(Actor::daemon(), &id, &attempt, judged)
                && !matches!(err.code, code::NOT_FOUND | code::CONFLICT)
            {
                log::warn!("agents: {id}: the model's reading of its stop is lost: {err}");
            }
        });
    }
}

impl Shared {
    pub(crate) fn log_stop_failure(&self, id: &str, effect: &str, cause: &str) {
        let name = self.rail().name_or_gone(id).unwrap_or_default();
        log_failure(
            &self.rail_view.data_dir.join("stop-check.log"),
            id,
            &name,
            effect,
            cause,
        );
    }
}

const LOG_LINES: usize = 200;

fn named_cause(cause: &str) -> Option<String> {
    let cause = cause.split_whitespace().collect::<Vec<_>>().join(" ");
    if cause.is_empty() {
        return None;
    }
    let status = cause.strip_prefix("exit: ").and_then(|rest| {
        rest.strip_prefix("exit status")
            .or_else(|| rest.strip_prefix("signal"))
    });
    let alone = status.is_some_and(|rest| {
        rest.chars()
            .all(|c| c.is_ascii_digit() || ":()_ ".contains(c) || c.is_ascii_uppercase())
    });
    Some(if alone {
        "no cause: the call exited without output".to_owned()
    } else {
        cause
    })
}

fn counted(line: &str) -> (&str, usize) {
    line.rsplit_once(" x")
        .and_then(|(rest, n)| Some((rest, n.parse().ok()?)))
        .unwrap_or((line, 1))
}

fn log_failure(path: &std::path::Path, id: &str, name: &str, effect: &str, cause: &str) {
    let Some(cause) = named_cause(cause) else {
        return;
    };
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let body = format!("agent {id} ({name}): {effect}: {cause}");
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().collect();
    let mut count = 1;
    if let Some(last) = lines.last().copied() {
        let (rest, n) = counted(last);
        if rest.split_once(' ').is_some_and(|(_, tail)| tail == body) {
            count = n + 1;
            lines.pop();
        }
    }
    let line = if count > 1 {
        format!("{now} {body} x{count}")
    } else {
        format!("{now} {body}")
    };
    log::warn!("agents: {line}");
    let kept = lines.split_at(lines.len().saturating_sub(LOG_LINES - 1)).1;
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(path, format!("{text}{line}\n"));
}

const ASKS: [&str; 21] = [
    "should i",
    "shall i",
    "do you want",
    "would you like",
    "want me to",
    "which would you",
    "which do you",
    "your call",
    "waiting for you",
    "waiting on you",
    "blocked on you",
    "need your",
    "need you to",
    "needs you",
    "input needed",
    "awaiting your",
    "please confirm",
    "please choose",
    "please decide",
    "reply with",
    "tell me which",
];

const ADDRESSES: [&str; 16] = [
    "you",
    "your",
    "please",
    "let me know",
    "which",
    "option",
    "options",
    "prefer",
    "whether",
    "confirm",
    "decide",
    "choose",
    "approve",
    "input",
    "blocked",
    "waiting",
];

const DONE: [&str; 13] = [
    "done",
    "complete",
    "completed",
    "finished",
    "merged",
    "pushed",
    "fixed",
    "implemented",
    "passes",
    "passed",
    "green",
    "shipped",
    "landed",
];

pub(crate) fn rules(text: &str) -> Verdict {
    if let Some(question) = card_question(model_input(text)) {
        return Verdict::Asks(question);
    }
    let tail = without_inline_code(&closing(model_input(text)));
    if tail.trim().is_empty() {
        return Verdict::Reports;
    }
    let lower = tail.to_lowercase();
    if POINTS_ELSEWHERE
        .iter()
        .any(|phrase| lower.contains(&format!("in {phrase} terminal")))
    {
        return Verdict::Reports;
    }
    if let Some(line) = question_line(&tail) {
        return asks(sentence(line));
    }
    let flat = format!(" {} ", without_denied(&tail).join(" "));
    let has = |list: &[&str]| {
        list.iter()
            .any(|phrase| flat.contains(&format!(" {phrase} ")))
    };
    if has(&ASKS) {
        return asks(sentence(&tail));
    }
    let addresses_user = ADDRESSES
        .iter()
        .filter(|word| **word != "waiting")
        .any(|word| flat.contains(&format!(" {word} ")));
    if has(&OWN_WORK) && !addresses_user {
        return Verdict::Reports;
    }
    if has(&ADDRESSES) && !has(&DONE) {
        Verdict::Unclear
    } else {
        Verdict::Reports
    }
}

const POINTS_ELSEWHERE: [&str; 4] = ["that", "its", "another", "the child's"];

fn asks(question: String) -> Verdict {
    readable(&question).map_or(Verdict::Reports, Verdict::Asks)
}

const OWN_WORK: [&str; 11] = [
    "check", "checks", "ci", "build", "builds", "shell", "shells", "timer", "run", "job", "jobs",
];

fn card_question(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let (last, body) = lines.split_last()?;
    if last.trim() != "```" {
        return None;
    }
    let open = body
        .iter()
        .rposition(|line| line.trim_start().starts_with("```"))?;
    if body.get(open)?.trim() != "```card" {
        return None;
    }
    let card: serde_json::Value = serde_json::from_str(&body.get(open + 1..)?.join("\n")).ok()?;
    card.get("questions")?
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .find_map(readable)
}

const MAX_INPUT: usize = 4000;

pub(crate) fn model_input(text: &str) -> &str {
    let from = text.len().saturating_sub(MAX_INPUT);
    let from = (from..=text.len())
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(text.len());
    text.get(from..).unwrap_or(text)
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_LABEL) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or(text).trim_end()),
        None => text.to_owned(),
    }
}

fn question_line(tail: &str) -> Option<&str> {
    tail.lines()
        .rev()
        .find(|line| !line.trim().is_empty() && !is_list_item(line))
        .filter(|line| {
            line.trim_end()
                .trim_end_matches(['"', '\'', ')', ']', '*', '_', '>'])
                .ends_with('?')
        })
}

fn sentence(text: &str) -> String {
    let upto = text.trim_end();
    let body = upto.strip_suffix(['?', '.', '!']).unwrap_or(upto);
    let from = body.rfind(['.', '!', '?', '\n']).map_or(0, |at| at + 1);
    let text = upto
        .get(from..)
        .unwrap_or(upto)
        .trim_matches(|mark: char| mark.is_whitespace() || "-*#>_\"'".contains(mark));
    cut(text)
}

const NEGATORS: [&str; 6] = ["nothing", "no", "not", "never", "nobody", "none"];

fn without_denied(text: &str) -> Vec<String> {
    let mut kept = Vec::new();
    for sentence in text.split(['.', '!', '\n']) {
        let list = words(sentence);
        let flat = format!(" {} ", list.join(" "));
        let denied = ASKS.iter().any(|phrase| {
            flat.find(&format!(" {phrase} ")).is_some_and(|at| {
                flat[..at]
                    .split(' ')
                    .any(|word| NEGATORS.contains(&word) || word.ends_with("n't"))
            })
        });
        if !denied {
            kept.extend(list);
        }
    }
    kept
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|mark: char| !mark.is_alphanumeric() && mark != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn closing(text: &str) -> String {
    let mut fenced = false;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                return false;
            }
            !fenced
        })
        .collect();
    let mut paragraphs = lines
        .split(|line| line.trim().is_empty())
        .filter(|paragraph| !paragraph.is_empty())
        .rev();
    let last = paragraphs.next().unwrap_or_default();
    let above = if last.first().is_some_and(|line| is_list_item(line)) {
        paragraphs.next().unwrap_or_default()
    } else {
        &[]
    };
    above
        .iter()
        .chain(last)
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    line.starts_with(['-', '*', '•', '('])
        || (digits > 0
            && line
                .get(digits..)
                .is_some_and(|rest| rest.starts_with(['.', ')'])))
}

fn without_inline_code(text: &str) -> String {
    let mut code = false;
    text.chars()
        .filter(|&mark| {
            if mark == '`' {
                code = !code;
                return false;
            }
            !code
        })
        .collect()
}

#[cfg(test)]
pub(crate) struct Absent;

#[cfg(test)]
#[async_trait]
impl StopModel for Absent {
    async fn question(&self, _text: &str) -> Result<Option<String>, String> {
        Err("no model".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(label: &str) -> Verdict {
        Verdict::Asks(label.to_owned())
    }

    #[test]
    fn a7180a_rules_tell_an_ask_from_a_report() {
        for (text, expected) in [
            ("All done. The PR is merged.", Verdict::Reports),
            ("Fixed the lint; `just check` passes.", Verdict::Reports),
            (
                "Updated three files.\n\nShould I publish three pages or five?",
                asks("Should I publish three pages or five?"),
            ),
            (
                "Two ways:\n\nWhich do you prefer?\n\n1. Ship now\n2. Wait",
                asks("Which do you prefer?"),
            ),
            (
                "Merged.\n\nWant me to open the follow-up",
                asks("Want me to open the follow-up"),
            ),
            (
                "I am blocked on you: need your login.",
                asks("I am blocked on you: need your login."),
            ),
            ("See https://x.test/a?b=1 for the build.", Verdict::Reports),
            (
                "Why it failed? The port was taken. Fixed.",
                Verdict::Reports,
            ),
            ("```\nlet a = b ? c : d;\n```\nDone.", Verdict::Reports),
            ("Merged. You can run `just check` now.", Verdict::Reports),
            ("Here is what you asked for.", Verdict::Unclear),
            ("Let me know if anything else breaks.", Verdict::Unclear),
        ] {
            assert_eq!(rules(text), expected, "{text}");
        }
    }

    #[test]
    fn a7180a_a_denied_ask_is_no_ask() {
        for (text, expected) in [
            ("Nothing is waiting on you.", Verdict::Reports),
            ("Nothing needs you right now.", Verdict::Reports),
            ("No input needed from you.", Verdict::Reports),
            ("I don't need you to do anything.", Verdict::Reports),
            ("Not blocked on you.", Verdict::Reports),
            (
                "I'm waiting on you to pick one.",
                asks("I'm waiting on you to pick one."),
            ),
            ("Should I ship it?", asks("Should I ship it?")),
        ] {
            assert_eq!(rules(text), expected, "{text}");
        }
    }

    #[test]
    fn a7180e_a_closing_card_with_questions_is_an_ask() {
        let card = |json: &str| format!("Answer q1 and q2 below.\n\n```card\n{json}\n```\n");
        assert_eq!(
            rules(&card(r#"{"questions":["", "Which format?", "Why?"]}"#)),
            asks("Which format?")
        );
    }

    #[test]
    fn a7180e_a_card_without_questions_is_no_ask() {
        for text in [
            "Done.\n\n```card\n{\"questions\":[]}\n```".to_owned(),
            "Done.\n\n```card\n{\"facts\":[\"a\"]}\n```".to_owned(),
            "Done.\n\n```card\n{not json\n```".to_owned(),
            "```card\n{\"questions\":[\"Which?\"]}\n```\n\nDone, merged.".to_owned(),
        ] {
            assert_eq!(rules(&text), Verdict::Reports, "{text}");
        }
    }

    #[test]
    fn a7180a_a_long_label_is_cut() {
        let Verdict::Asks(label) = rules(&format!("{}?", "word ".repeat(60))) else {
            panic!("a question asks");
        };
        assert!(label.chars().count() <= MAX_LABEL + 1);
        assert!(label.ends_with('…'));
    }

    use crate::events::a7180_tests::fixture;
    use std::sync::atomic::Ordering;

    fn stop_log(fixture: &crate::events::a7180_tests::Fixture) -> String {
        std::fs::read_to_string(fixture.shared.rail_view.data_dir.join("stop-check.log"))
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn sn1_a_failed_call_retries_once_and_logs_only_the_second_failure() {
        let fixture = fixture(Err("exit: exit status: 1: boom"), None);
        fixture.turn("Here is what you asked for.");
        fixture.settle(2).await;
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 2);
        assert_eq!(stop_log(&fixture).lines().count(), 1);
        assert_eq!(fixture.status()["kind"], "idle");
    }

    #[tokio::test]
    async fn sn1_a_retry_that_answers_writes_no_line() {
        let fixture = fixture(Ok(None), None);
        fixture.fail_first.store(true, Ordering::SeqCst);
        fixture.turn("Here is what you asked for.");
        fixture.settle(2).await;
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 2);
        assert_eq!(stop_log(&fixture), "");
    }

    #[test]
    fn sn2_the_same_cause_five_times_is_one_line_x5() {
        let fixture = fixture(Ok(None), None);
        for _ in 0..5 {
            fixture
                .shared
                .log_stop_failure(&fixture.id, IDLE_UNREAD, "boom");
        }
        let log = stop_log(&fixture);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.trim_end().ends_with("boom x5"), "{log}");
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, "other");
        fixture
            .shared
            .log_stop_failure("agent-other", IDLE_UNREAD, "other");
        assert_eq!(stop_log(&fixture).lines().count(), 3);
    }

    #[test]
    fn sn3_an_empty_cause_is_refused() {
        let fixture = fixture(Ok(None), None);
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, " \n ");
        assert_eq!(stop_log(&fixture), "");
    }

    #[test]
    fn sn3_an_exit_status_alone_is_never_the_line() {
        let fixture = fixture(Ok(None), None);
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, "exit: exit status: 1");
        let log = stop_log(&fixture);
        assert!(
            log.contains("no cause: the call exited without output"),
            "{log}"
        );
        assert!(!log.contains("exit status"), "{log}");
    }

    #[test]
    fn u10290a_a_stop_pointing_to_another_terminal_stays_idle() {
        assert_eq!(
            rules(
                "Approve the Python script that lists git worktrees and branches in that Terminal?"
            ),
            Verdict::Reports
        );
        assert_eq!(
            rules("Should I publish three pages or five?"),
            asks("Should I publish three pages or five?")
        );
    }

    const OWN_WORK_STOP: &str = "Waiting for the check run to finish so its log can be read.";

    #[tokio::test]
    async fn ny1_a_stop_waiting_on_its_own_work_stays_idle() {
        assert_eq!(rules(OWN_WORK_STOP), Verdict::Reports);
        for answer in [Ok(Some("{}")), Ok(Some("")), Ok(Some("null")), Ok(None)] {
            for text in [OWN_WORK_STOP, "Waiting.", "Here is what you asked for."] {
                let fixture = fixture(answer, None);
                fixture.turn(text);
                fixture.settle(0).await;
                for _ in 0..50 {
                    tokio::task::yield_now().await;
                }
                assert_eq!(fixture.status()["kind"], "idle", "{text} {answer:?}");
            }
        }
    }

    #[test]
    fn ny2_an_answer_without_words_is_no_question() {
        for text in [
            "{}",
            "[]",
            "null",
            "",
            "?",
            "...",
            "\"\"",
            "{\"a\":1}",
            "  ",
        ] {
            assert_eq!(readable(text), None, "{text:?}");
            assert!(!readable_label(&label(text)), "{text:?}");
        }
        assert_eq!(
            readable(" Which  format? ").as_deref(),
            Some("Which format?")
        );
        assert_eq!(rules("Should I ?"), asks("Should I ?"));
    }

    #[tokio::test]
    async fn ny2_a_non_question_answer_is_logged_in_the_stop_check_log() {
        let fixture = fixture(Ok(Some("{}")), None);
        fixture.turn("Here is what you asked for.");
        fixture.settle(1).await;
        let log = fixture.shared.rail_view.data_dir.join("stop-check.log");
        let text = loop {
            if let Ok(text) = std::fs::read_to_string(&log) {
                break text;
            }
            tokio::task::yield_now().await;
        };
        assert!(
            text.contains(&fixture.id) && text.contains("answer is no question"),
            "{text}"
        );
        assert!(!text.contains("{}"), "{text}");
        assert_eq!(fixture.status()["kind"], "idle");
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
    }
}
