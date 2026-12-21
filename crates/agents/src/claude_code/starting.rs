//! The spawn seam of a Claude Code Agent: working until it says otherwise.

use super::waiting::Pending;
use super::{ClaudeCode, Ending, Kind};
use crate::{AgentAdapter, View};
use contracts::Status;

pub(crate) fn quiet_prompt(lines: &[String]) -> bool {
    crate::jobs::prompt_row_empty(lines)
        && pre_session_question(lines).is_none()
        && !lines.iter().any(|line| line.contains("esc to interrupt"))
}

fn is_question(text: &str) -> bool {
    let lower = text.to_lowercase();
    text.contains("New MCP server found in this project")
        || ["allow", "external", "claude.md", "import"]
            .iter()
            .all(|word| lower.contains(word))
}

fn trust_question(lines: &[String]) -> Option<String> {
    let cells: Vec<&str> = lines
        .iter()
        .map(|line| line.trim_matches(['│', ' ']))
        .collect();
    cells
        .iter()
        .any(|text| text.contains("directory you created or one you trust"))
        .then_some(())?;
    let mut after = cells
        .iter()
        .skip_while(|text| !text.starts_with("Adding a new directory"));
    let first = after.next()?;
    let named = first.split_once(':').map_or("", |(_, rest)| rest.trim());
    let dir = if named.is_empty() {
        after.find(|text| !text.is_empty())?
    } else {
        named
    };
    Some(format!("waiting on a trust prompt for {dir}"))
}

pub(crate) fn pre_session_question(lines: &[String]) -> Option<String> {
    trust_question(lines).or_else(|| {
        lines.iter().find_map(|line| {
            let text = line.trim_matches(['│', ' ']);
            is_question(text).then(|| text.to_owned())
        })
    })
}

/// The spawn seam: the adapter of a program that has just started, working until it says
/// otherwise, and its first view.
pub(crate) fn starting(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let adapter = ClaudeCode::starting(clock);
    let view = adapter.view();
    (Box::new(adapter), view)
}

/// B56: `starting`, for a program whose first prompt is typed after the session starts.
pub(crate) fn starting_prompted(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let mut adapter = ClaudeCode::starting(clock);
    adapter.awaiting_prompt = true;
    let view = adapter.view();
    (Box::new(adapter), view)
}

/// PS9.2: `starting`, for an Agent whose tooling pushes no Signal.
#[cfg(feature = "test-support")]
pub(crate) fn hookless(
    clock: impl Fn() -> i64 + Send + 'static,
) -> (Box<dyn AgentAdapter + Send>, View) {
    let adapter = ClaudeCode::starting(clock).without_hooks();
    let view = adapter.view();
    (Box::new(adapter), view)
}

impl ClaudeCode {
    /// TS13, TS15: still `starting`, with no Signal yet; an Agent owing a first prompt included.
    pub(super) fn starting_unsignalled(&self) -> bool {
        self.hooked
            && self.ending == Ending::Running
            && (self.pre_question
                || self.lapsed_start
                || self
                    .status
                    .as_ref()
                    .is_some_and(|s| s.kind == Kind::Working && s.label == "starting"))
    }

    pub(super) fn read_start_screen(&mut self, lines: &[String]) -> Option<Status> {
        if !self.starting_unsignalled() {
            return None;
        }
        match (pre_session_question(lines), self.pre_question) {
            (Some(question), false) => {
                self.pre_question = true;
                self.source.pending = Some(Pending::Other(question.clone()));
                self.settle(Kind::NeedsYou, question)
            }
            (None, true) => self.end_pre_question(),
            _ => None,
        }
    }

    pub(super) fn end_pre_question(&mut self) -> Option<Status> {
        if !std::mem::take(&mut self.pre_question) {
            return None;
        }
        if self.lapsed_start {
            return self.settle(Kind::Idle, "idle".into());
        }
        self.settle(Kind::Working, "starting".into())
    }
}
