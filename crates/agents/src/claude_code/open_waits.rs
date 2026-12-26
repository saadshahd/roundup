use contracts::Kind;
use serde_json::Value;

use super::status_label::answered;

fn unanswered_repl_question(payload: &Value) -> bool {
    payload["tool_name"] == "AskUserQuestion"
        && payload["tool_use_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("repl_"))
        && !answered(payload)
}

#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq, Hash))]
struct Wait(Value);

impl Wait {
    fn field(&self, name: &str) -> &Value {
        self.0.get(name).unwrap_or(&Value::Null)
    }

    fn agent(&self) -> Option<&str> {
        self.field("agent_id").as_str()
    }

    fn is_elicitation(&self) -> bool {
        self.field("hook_event_name") == "Elicitation"
    }

    fn asks_for(&self, done: &Value) -> bool {
        let same = |field: &str| self.field(field).as_str() == done[field].as_str();
        done["tool_name"].is_null() || same("tool_name") && same("agent_id")
    }
}

pub(super) enum HookReach {
    Passes,
    EndsTheLastWait,
    HeldByAWait,
    TurnBehindAWait,
}

#[derive(Default)]
#[cfg_attr(test, derive(Clone, Debug, PartialEq, Eq, Hash))]
pub(super) struct Waits {
    open: Vec<Wait>,
    star_since_tool: bool,
    blocked: bool,
}

impl Waits {
    pub(super) fn is_open(&self) -> bool {
        !self.open.is_empty()
    }

    pub(super) fn count(&self) -> usize {
        self.open.len()
    }

    pub(super) fn last_opening(&self) -> Option<&Value> {
        self.open.last().map(|wait| &wait.0)
    }

    pub(super) fn close(&mut self) {
        self.open.clear();
    }

    pub(super) fn star(&mut self) {
        self.star_since_tool = true;
    }

    pub(super) fn answered_by_spinner(&mut self) -> bool {
        let answered = std::mem::take(&mut self.star_since_tool) && self.is_open();
        if answered {
            self.close();
        }
        answered
    }

    pub(super) fn answered_by_report(&mut self, reported: Kind) -> bool {
        let was_blocked = std::mem::replace(&mut self.blocked, reported == Kind::NeedsYou);
        let answered = was_blocked && reported == Kind::Working && self.is_open();
        if answered {
            self.close();
        }
        answered
    }

    pub(super) fn hook(&mut self, payload: &Value) -> HookReach {
        let event = payload["hook_event_name"].as_str().unwrap_or_default();
        if !self.is_open() && matches!(event, "PreToolUse" | "UserPromptSubmit") {
            self.star_since_tool = false;
        }
        if matches!(event, "PermissionRequest" | "Elicitation") {
            self.open.push(Wait(payload.clone()));
            return HookReach::Passes;
        }
        if !self.is_open() {
            return HookReach::Passes;
        }
        self.end_with(event, payload);
        let main_turn = matches!(event, "UserPromptSubmit" | "Stop" | "StopFailure")
            || event == "Interrupt" && payload["agent_id"].is_null();
        match (self.is_open(), main_turn) {
            (false, _) => HookReach::EndsTheLastWait,
            (true, true) => HookReach::TurnBehindAWait,
            (true, false) => HookReach::HeldByAWait,
        }
    }

    fn end_with(&mut self, event: &str, payload: &Value) {
        let by = payload["agent_id"].as_str();
        let main_thread = |wait: &Wait| wait.is_elicitation() || wait.agent().is_none();
        match event {
            "SessionStart" | "SessionEnd" => self.close(),
            "UserPromptSubmit" | "Stop" | "StopFailure" => {
                self.open.retain(|wait| !main_thread(wait));
            }
            "Interrupt" if by.is_none() => self.open.retain(|wait| !main_thread(wait)),
            "Interrupt" | "SubagentStop" if by.is_some() => {
                self.open
                    .retain(|wait| main_thread(wait) || wait.agent() != by);
            }
            "ElicitationResult" => self.open.retain(|wait| !wait.is_elicitation()),
            "PostToolUse" if unanswered_repl_question(payload) => {}
            "PostToolUse" | "PostToolUseFailure" => {
                let tool = payload["tool_name"].as_str().unwrap_or_default();
                if tool.starts_with("mcp__") {
                    self.open.retain(|wait| !wait.is_elicitation());
                }
                let same_input = |wait: &Wait| *wait.field("tool_input") == payload["tool_input"];
                let mut open = self.open.iter();
                let exact = open.position(|wait| wait.asks_for(payload) && same_input(wait));
                let any = || self.open.iter().position(|wait| wait.asks_for(payload));
                if let Some(at) = exact.or_else(any) {
                    self.open.remove(at);
                }
            }
            _ => {}
        }
    }
}
