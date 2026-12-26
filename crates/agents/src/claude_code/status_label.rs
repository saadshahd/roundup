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
pub(super) struct Wait {
    tool: Option<String>,
    agent_id: Option<String>,
    starred: bool,
}

impl Wait {
    pub(super) fn opened_by(payload: &Value) -> Option<Self> {
        match payload["hook_event_name"].as_str()? {
            "PermissionRequest" => Some(Self {
                tool: payload["tool_name"].as_str().map(str::to_owned),
                agent_id: payload["agent_id"].as_str().map(str::to_owned),
                starred: false,
            }),
            "Elicitation" => Some(Self {
                tool: None,
                agent_id: None,
                starred: false,
            }),
            _ => None,
        }
    }

    pub(super) fn star(&mut self) {
        self.starred = true;
    }

    pub(super) fn answered_by_spinner(&self) -> bool {
        self.starred && self.agent_id.is_none()
    }

    pub(super) fn ends_with(&self, payload: &Value) -> bool {
        let tool = payload["tool_name"].as_str();
        match payload["hook_event_name"].as_str() {
            Some(
                "UserPromptSubmit" | "Stop" | "StopFailure" | "SessionStart" | "SessionEnd"
                | "PermissionRequest" | "Elicitation" | "ElicitationResult",
            ) => true,
            Some("Interrupt") => self.agent_id.as_deref() == payload["agent_id"].as_str(),
            Some("PostToolUse") if unanswered_repl_question(payload) => false,
            Some("PostToolUse" | "PostToolUseFailure") => match (&self.tool, tool) {
                (Some(waiting), Some(done)) => {
                    waiting == done && self.agent_id.as_deref() == payload["agent_id"].as_str()
                }
                (None, Some(done)) => done.starts_with("mcp__"),
                (_, None) => true,
            },
            _ => false,
        }
    }
}
