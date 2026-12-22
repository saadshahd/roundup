//! What a hook payload means to the owner: its Kind and the cause-and-next-step labels (U5151b, U5151d).

use contracts::Kind;
use serde_json::Value;

/// What one hook payload says about the Agent. `None` for events that say nothing: the late
/// permission Notification, the spurious `SubagentStop` and display noise; an unknown event also
/// goes to stderr.
pub(super) fn hook_status(payload: &Value) -> Option<(Kind, String)> {
    let text = |field: &str| payload[field].as_str().map(str::to_owned);
    // Only the event name is logged: the rest of a payload carries prompts and tool input.
    let Some(event) = payload["hook_event_name"].as_str() else {
        log::warn!("agents: ignoring a hook payload with no event name");
        return None;
    };
    match event {
        "SessionStart" | "Stop" => Some((Kind::Idle, "idle".into())),
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "PostToolUseFailure"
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

/// U5151d: what a `SessionEnd` reason means to the owner. An unrecognised reason is kept
/// verbatim; a missing or empty one reads as plain `done`.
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

/// U5151b: the cause and next step for a `StopFailure` code. An unrecognised code is kept
/// verbatim; a missing or empty one says Claude gave no reason. The next turn's status replaces
/// the failure mark (U5151c).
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

/// U6248b: the cause of a `StopFailure` label that waiting can heal (`overloaded`, `rate_limit`,
/// `server_error`); `None` for every other label.
pub fn transient_cause(label: &str) -> Option<&'static str> {
    [
        "Claude's request limit was reached",
        "Claude is overloaded",
        "Claude's servers failed",
    ]
    .into_iter()
    .find(|cause| label.starts_with(cause))
}

/// The question being asked; else the tool name, with its command when it has one.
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

/// What the MCP server asks; else the server's name.
fn elicitation_label(payload: &Value) -> String {
    let text = |field: &str| payload[field].as_str().filter(|text| !text.is_empty());
    text("message")
        .or(text("mcp_server_name"))
        .unwrap_or("MCP server")
        .to_owned()
}

/// RQ4: a REPL script's `AskUserQuestion` returns at once with no answer while its dialog still
/// waits; the answer then arrives as that call's answered `PostToolUse` or the `UserPromptSubmit`
/// of the REPL's own event.
fn unanswered_repl_question(payload: &Value) -> bool {
    payload["tool_name"] == "AskUserQuestion"
        && payload["tool_use_id"]
            .as_str()
            .is_some_and(|id| id.starts_with("repl_"))
        && !answered(payload)
}

/// RQ3: whether a `PostToolUse` carries the user's answers: in its whole `tool_response`, or as
/// the mark the cut line keeps in its place (A8473m spools only a preview of the response).
pub(super) fn answered(payload: &Value) -> bool {
    payload[super::cut::ANSWERED] == true
        || payload
            .pointer("/tool_response/answers")
            .and_then(Value::as_object)
            .is_some_and(|answers| !answers.is_empty())
}

/// U8030a: a dialog the vendor blocks on. Only its own answer, an Esc, a stop or a session
/// boundary ends it; every other Signal leaves the Agent `needs-you`.
pub(super) struct Wait {
    /// The tool the dialog is for; `None` for an MCP elicitation, answered through an MCP tool.
    tool: Option<String>,
    /// The subagent that asked; `None` for the main thread.
    agent_id: Option<String>,
}

impl Wait {
    /// The wait `payload` opens, if it is one.
    pub(super) fn opened_by(payload: &Value) -> Option<Self> {
        match payload["hook_event_name"].as_str()? {
            "PermissionRequest" => Some(Self {
                tool: payload["tool_name"].as_str().map(str::to_owned),
                agent_id: payload["agent_id"].as_str().map(str::to_owned),
            }),
            "Elicitation" => Some(Self {
                tool: None,
                agent_id: None,
            }),
            _ => None,
        }
    }

    /// Whether `payload` is the wait's end or a new dialog replacing it.
    pub(super) fn ends_with(&self, payload: &Value) -> bool {
        let tool = payload["tool_name"].as_str();
        match payload["hook_event_name"].as_str() {
            Some(
                "UserPromptSubmit" | "Stop" | "StopFailure" | "SessionStart" | "SessionEnd"
                | "PermissionRequest" | "Elicitation" | "ElicitationResult",
            ) => true,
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
