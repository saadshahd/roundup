use contracts::Kind;
use serde_json::Value;

pub(super) fn hook_status(payload: &Value) -> Option<(Kind, String)> {
    let text = |field: &str| payload[field].as_str().map(str::to_owned);
    let Some(event) = payload["hook_event_name"].as_str() else {
        log::warn!("agents: ignoring a hook payload with no event name");
        return None;
    };
    match event {
        "SessionStart" | "Stop" => Some((Kind::Idle, "idle".into())),
        "Interrupt" if payload["agent_id"].is_null() => Some((Kind::Idle, "idle".into())),
        "Interrupt" | "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure"
        | "ElicitationResult" => Some((Kind::Working, "working".into())),
        "PermissionRequest" => Some((Kind::NeedsYou, permission_label(payload))),
        "SpoolSetAside" => Some((Kind::NeedsYou, text("label").unwrap_or_default())),
        "Elicitation" => Some((Kind::NeedsYou, elicitation_label(payload))),
        "StopFailure" => Some((Kind::Error, failure_label(payload["error"].as_str()))),
        "SessionEnd" => Some((Kind::Done, session_end_label(text("reason").as_deref()))),
        "Notification" | "PreCompact" | "SubagentStart" | "SubagentStop" | "MessageDisplay"
        | "PostToolBatch" => None,
        other => {
            log::warn!("agents: ignoring an unrecognised hook event {other}");
            None
        }
    }
}

fn session_end_label(reason: Option<&str>) -> String {
    match reason.map(str::trim).unwrap_or_default() {
        "" | "other" => "done".into(),
        "clear" => "Session cleared; send a message to start again".into(),
        "resume" => "Session replaced by a resumed one".into(),
        "logout" => "Claude signed out; sign in from its Terminal, then send a message".into(),
        "prompt_input_exit" => {
            "Claude was exited from its prompt; send a message to restart it".into()
        }
        "bypass_permissions_disabled" => {
            "Claude ended because bypassing permissions is disabled; check its settings, then retry"
                .into()
        }
        other => format!("Session ended: {other}"),
    }
}

fn failure_label(code: Option<&str>) -> String {
    let (cause, next) = match code.map(str::trim).unwrap_or_default() {
        "rate_limit" => (
            "Claude's request limit was reached",
            "wait, then send a message to retry",
        ),
        "overloaded" => ("Claude is overloaded", "wait, then send a message to retry"),
        "authentication_failed" => (
            "Claude could not sign in",
            "open its Terminal, sign in, then retry",
        ),
        "oauth_org_not_allowed" => (
            "This login cannot use the organization",
            "check Claude's organization and login, then retry",
        ),
        "account_on_hold" => (
            "The account is on hold",
            "resolve its account restriction, then retry",
        ),
        "billing_error" => (
            "Claude refused the account's billing",
            "resolve billing in the provider account, then retry",
        ),
        "invalid_request" => (
            "Claude rejected the request",
            "check the Terminal details and revise the request before retrying",
        ),
        "model_not_found" => (
            "The chosen Model is unavailable",
            "choose an available Model, then retry",
        ),
        "server_error" => (
            "Claude's servers failed",
            "send the Agent a message to retry",
        ),
        "max_output_tokens" => (
            "Claude reached its response limit",
            "send a message asking it to continue in smaller steps",
        ),
        "cloud_credential_error" => (
            "Cloud credentials could not load",
            "repair the configured credentials, then retry",
        ),
        "unknown" => (
            "Claude failed without a classified cause",
            "inspect its Terminal, then retry",
        ),
        "" => (
            "Claude ended the turn without a reason",
            "inspect its Terminal, then retry",
        ),
        other => {
            return format!("Claude failed with {other}; inspect its Terminal, then retry.");
        }
    };
    format!("{cause}; {next}.")
}

pub fn transient_cause(label: &str) -> Option<&'static str> {
    [
        "Claude's request limit was reached",
        "Claude is overloaded",
        "Claude's servers failed",
    ]
    .into_iter()
    .find(|cause| label.starts_with(cause))
}

pub(super) fn permission_label(payload: &Value) -> String {
    let text = |pointer: &str| payload.pointer(pointer).and_then(Value::as_str);
    let tool = text("/tool_name").unwrap_or("tool");
    let question = text("/tool_input/questions/0/question");
    match (question, text("/tool_input/command")) {
        (Some(question), _) if !question.trim().is_empty() => question.to_owned(),
        (Some(_), Some(command)) => format!("{tool}: {command}"),
        (Some(_), None) => tool.to_owned(),
        (None, Some(command)) => format!("{tool}: {command}"),
        (None, None) => tool.to_owned(),
    }
}

fn elicitation_label(payload: &Value) -> String {
    let text = |field: &str| payload[field].as_str().filter(|text| !text.is_empty());
    text("message")
        .or(text("mcp_server_name"))
        .unwrap_or("MCP server")
        .to_owned()
}

fn unanswered_repl_question(payload: &Value) -> bool {
    payload["tool_name"] == "AskUserQuestion"
        && payload["tool_use_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("repl_"))
        && !answered(payload)
}

pub(super) fn answered(payload: &Value) -> bool {
    payload[super::cut::ANSWERED] == true
        || payload
            .pointer("/tool_response/answers")
            .and_then(Value::as_object)
            .is_some_and(|answers| !answers.is_empty())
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
