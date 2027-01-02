use async_trait::async_trait;
use contracts::decide::{Answer, Question};
use contracts::extension::DecideVerdict;
use contracts::{Actor, Kind};
use rpc::code;
use std::sync::Arc;
use std::time::Duration;

use crate::claude_code::decide::{Mode, log_beside};
use crate::claude_code::{Decider, Point};
use crate::closing::{closing, model_input, readable, sentence, without_inline_code};
use crate::core::here;
use crate::{Observation, Shared};

pub(crate) const MODEL_BOUND: Duration = Duration::from_secs(20);

const ASKS_LABEL: &str = "asks: ";

const IDLE_UNREAD: &str = "its stop stays idle, unread by the model";

const ASKS_UNREAD: &str = "its unsure stop shows needs-you, unread by the model";

pub(crate) fn label(question: &str) -> String {
    format!("{ASKS_LABEL}{question}")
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
    let closing = closing(model_input(text));
    let tail = without_inline_code(&closing);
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
                                match built_in {
                                    Err(cause) => {
                                        match first_words(&request.sentences, &stop.text)
                                            .and_then(|words| readable(&words))
                                        {
                                            Some(words) => {
                                                shared
                                                    .log_stop_failure(&id, ASKS_UNREAD, &cause)
                                                    .await;
                                                Ok(Reading::Asks(words))
                                            }
                                            None => Err(cause),
                                        }
                                    }
                                    settled => settled,
                                }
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
                Err(err) => return shared.log_stop_failure(&id, IDLE_UNREAD, &err).await,
            };
            let judged = Observation::Judged {
                turn: stop.turn.clone(),
                started: stop.started,
                question,
            };
            if let Err(err) = shared
                .observe_on_core(Actor::daemon(), &id, &attempt, judged)
                .await
                && !matches!(err.code, code::NOT_FOUND | code::CONFLICT)
            {
                log::warn!("agents: {id}: the model's reading of its stop is lost: {err}");
            }
        });
    }
}

impl Shared {
    pub(crate) async fn log_stop_failure(self: &Arc<Self>, id: &str, effect: &str, cause: &str) {
        let key = id.to_owned();
        let name = self
            .on_state(here!(), move |state| {
                state.rail().name_or_gone(&key).unwrap_or_default()
            })
            .await;
        crate::stop_log::log_failure(
            &self.rail_view.data_dir.join("stop-check.log"),
            id,
            &name,
            effect,
            cause,
        );
    }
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

    use crate::closing::tests::UNSURE;
    use crate::closing::{Verdict, rules};
    use crate::events::a7180_tests::fixture;
    use std::sync::atomic::Ordering;

    fn stop_log(fixture: &crate::events::a7180_tests::Fixture) -> String {
        std::fs::read_to_string(fixture.shared.rail_view.data_dir.join("stop-check.log"))
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn sn1_a_failed_call_retries_once_and_logs_only_the_second_failure() {
        let fixture = fixture(Err("exit: exit status: 1: boom"), None);
        fixture.turn(UNSURE);
        fixture.settle(2).await;
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        fixture.shared.on_core(here!(), |_| ()).await;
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
        fixture.turn(UNSURE);
        fixture.settle(2).await;
        for _ in 0..50 {
            tokio::task::yield_now().await;
        }
        assert_eq!(fixture.calls.load(Ordering::SeqCst), 2);
        assert_eq!(stop_log(&fixture), "");
    }

    #[tokio::test]
    async fn sn2_the_same_cause_five_times_is_one_line_x5() {
        let fixture = fixture(Ok(None), None);
        for _ in 0..5 {
            fixture
                .shared
                .log_stop_failure(&fixture.id, IDLE_UNREAD, "boom")
                .await;
        }
        let log = stop_log(&fixture);
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.trim_end().ends_with("boom x5"), "{log}");
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, "other")
            .await;
        fixture
            .shared
            .log_stop_failure("agent-other", IDLE_UNREAD, "other")
            .await;
        assert_eq!(stop_log(&fixture).lines().count(), 3);
    }

    #[tokio::test]
    async fn sn3_an_empty_cause_is_refused() {
        let fixture = fixture(Ok(None), None);
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, " \n ")
            .await;
        assert_eq!(stop_log(&fixture), "");
    }

    #[tokio::test]
    async fn sn3_an_exit_status_alone_is_never_the_line() {
        let fixture = fixture(Ok(None), None);
        fixture
            .shared
            .log_stop_failure(&fixture.id, IDLE_UNREAD, "exit: exit status: 1")
            .await;
        let log = stop_log(&fixture);
        assert!(
            log.contains("no cause: the call exited without output"),
            "{log}"
        );
        assert!(!log.contains("exit status"), "{log}");
    }

    const OWN_WORK_STOP: &str = "Waiting for the check run to finish so its log can be read.";

    #[tokio::test]
    async fn ny1_a_stop_waiting_on_its_own_work_stays_idle() {
        assert_eq!(rules(OWN_WORK_STOP), Verdict::Reports);
        for answer in [Ok(Some("{}")), Ok(Some("")), Ok(Some("null")), Ok(None)] {
            for text in [OWN_WORK_STOP, "Waiting.", UNSURE] {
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
        assert_eq!(rules("Should I ?"), Verdict::Asks("Should I ?".into()));
    }

    #[tokio::test]
    async fn ny2_a_non_question_answer_is_logged_in_the_stop_check_log() {
        let fixture = fixture(Ok(Some("{}")), None);
        fixture.turn(UNSURE);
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
