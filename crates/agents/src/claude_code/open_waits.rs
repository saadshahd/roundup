use contracts::Kind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::status_label::answered;

fn unanswered_repl_question(payload: &Value) -> bool {
    payload["tool_name"] == "AskUserQuestion"
        && payload["tool_use_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("repl_"))
        && !answered(payload)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(Hash))]
struct Dialog(Value);

impl Dialog {
    fn field(&self, name: &str) -> &Value {
        self.0.get(name).unwrap_or(&Value::Null)
    }

    fn agent(&self) -> Option<&str> {
        self.field("agent_id").as_str()
    }

    fn is_elicitation(&self) -> bool {
        self.field("hook_event_name") == "Elicitation"
    }

    fn of_the_main_thread(&self) -> bool {
        self.is_elicitation() || self.agent().is_none()
    }

    fn asks_for(&self, done: &Value) -> bool {
        let same = |field: &str| self.field(field).as_str() == done[field].as_str();
        done["tool_name"].is_null() || same("tool_name") && same("agent_id")
    }
}

pub(super) enum HookReach {
    Passes,
    EndsTheLastWait,
    BehindAWait,
}

pub(super) enum Shown<'a> {
    Dialog(&'a Value),
    ClosingQuestion(&'a str),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(Hash))]
#[serde(default)]
pub(super) struct Waits {
    dialogs: Vec<Dialog>,
    closing_question: Option<String>,
    star_since_tool: bool,
    blocked: bool,
}

impl Waits {
    pub(super) fn is_open(&self) -> bool {
        self.shown().is_some()
    }

    pub(super) fn shown(&self) -> Option<Shown<'_>> {
        let dialog = self.dialogs.last().map(|dialog| Shown::Dialog(&dialog.0));
        dialog.or_else(|| {
            let label = self.closing_question.as_deref();
            label.map(Shown::ClosingQuestion)
        })
    }

    pub(super) fn close(&mut self) {
        self.dialogs.clear();
        self.closing_question = None;
    }

    pub(super) fn main_thread_closes_with(&mut self, question: Option<String>) {
        self.closing_question = question;
    }

    pub(super) fn has_closing_question(&self) -> bool {
        self.closing_question.is_some()
    }

    pub(super) fn is_only_a_closing_question(&self) -> bool {
        self.dialogs.is_empty() && self.has_closing_question()
    }

    pub(super) fn star(&mut self) {
        self.star_since_tool = true;
    }

    pub(super) fn answered_by_spinner(&mut self) -> bool {
        let answered = std::mem::take(&mut self.star_since_tool) && !self.dialogs.is_empty();
        if answered {
            self.dialogs.clear();
        }
        answered
    }

    pub(super) fn answered_by_report(&mut self, reported: Kind) -> bool {
        let blocked = reported == Kind::NeedsYou;
        let was_blocked = std::mem::replace(&mut self.blocked, blocked);
        let answered = was_blocked && !blocked && !self.dialogs.is_empty();
        if answered {
            self.dialogs.clear();
        }
        answered
    }

    pub(super) fn hook(&mut self, payload: &Value) -> HookReach {
        let event = payload["hook_event_name"].as_str().unwrap_or_default();
        if self.dialogs.is_empty() && matches!(event, "PreToolUse" | "UserPromptSubmit") {
            self.star_since_tool = false;
        }
        if matches!(event, "PermissionRequest" | "Elicitation") {
            self.dialogs.push(Dialog(payload.clone()));
            return HookReach::Passes;
        }
        if !self.is_open() {
            return HookReach::Passes;
        }
        self.end_with(event, payload);
        let main_thread = payload["agent_id"].is_null();
        let turn = matches!(
            event,
            "UserPromptSubmit" | "Stop" | "StopFailure" | "Interrupt"
        );
        if !self.is_open() {
            HookReach::EndsTheLastWait
        } else if main_thread && (turn || self.dialogs.is_empty()) {
            HookReach::Passes
        } else {
            HookReach::BehindAWait
        }
    }

    fn end_with(&mut self, event: &str, payload: &Value) {
        let by = payload["agent_id"].as_str();
        match event {
            "SessionStart" | "SessionEnd" => self.close(),
            "UserPromptSubmit" | "Stop" | "StopFailure" => {
                self.dialogs
                    .retain(|dialog| !dialog.of_the_main_thread() && dialog.agent() != by);
            }
            "Interrupt" if by.is_none() => {
                self.dialogs.retain(|dialog| !dialog.of_the_main_thread());
            }
            "Interrupt" | "SubagentStop" if by.is_some() => {
                self.dialogs
                    .retain(|dialog| dialog.of_the_main_thread() || dialog.agent() != by);
            }
            "ElicitationResult" => self.dialogs.retain(|dialog| !dialog.is_elicitation()),
            "PostToolUse" if unanswered_repl_question(payload) => {}
            "PostToolUse" | "PostToolUseFailure" => {
                let tool = payload["tool_name"].as_str().unwrap_or_default();
                if tool.starts_with("mcp__") {
                    self.dialogs.retain(|dialog| !dialog.is_elicitation());
                }
                let same_input =
                    |dialog: &Dialog| *dialog.field("tool_input") == payload["tool_input"];
                let mut open = self.dialogs.iter();
                let exact = open.position(|dialog| dialog.asks_for(payload) && same_input(dialog));
                let any = || {
                    self.dialogs
                        .iter()
                        .position(|dialog| dialog.asks_for(payload))
                };
                if let Some(at) = exact.or_else(any) {
                    self.dialogs.remove(at);
                }
            }
            _ => {}
        }
    }
}
