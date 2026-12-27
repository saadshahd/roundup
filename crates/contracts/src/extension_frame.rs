use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::BTreeMap;

use crate::decide::Question;
use crate::extension::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Why roundup stops an Extension.")]
pub enum StopReason {
    User,
    Reload,
    Rupd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Who pressed.")]
pub enum By {
    User,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "Through what the press came.")]
pub enum Via {
    App,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "t", rename_all = "camelCase")]
#[schemars(
    description = "A frame an Extension writes, one JSON line, `t` naming it. A reader ignores a `t` it does not know."
)]
pub enum FromExtension {
    #[schemars(description = "`register` finished: the declared actions.")]
    Registered {
        #[serde(default)]
        #[specta(type = Vec<BTreeMap<String, specta_typescript::Unknown>>)]
        actions: Vec<Value>,
    },
    #[schemars(description = "A `$` call for the host to answer.")]
    Call {
        #[specta(type = specta_typescript::Number)]
        id: u64,
        path: String,
        #[serde(default)]
        #[specta(type = specta_typescript::Unknown)]
        params: Value,
    },
    #[schemars(description = "One run's end.")]
    Result {
        #[specta(type = specta_typescript::Number)]
        id: u64,
        #[serde(default)]
        #[specta(type = specta_typescript::Unknown)]
        answer: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        failure: Option<String>,
    },
    #[schemars(description = "`register` threw.")]
    Failed {
        #[serde(default)]
        cause: String,
    },
    #[schemars(description = "The panel to draw for Ask `ask`.")]
    Show { ask: u32, panel: Panel },
    #[schemars(description = "A line of the Extension's own state.")]
    Health {
        #[schemars(length(max = 80))]
        note: String,
    },
    #[schemars(
        description = "ED4: the answers to a `decide` frame's questions, each an `Answer` typed to its question."
    )]
    Decided {
        id: String,
        #[serde(default)]
        #[specta(type = Vec<BTreeMap<String, specta_typescript::Unknown>>)]
        answers: Vec<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        failure: Option<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[specta(optional)]
        fixable: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(description = "What a `todo` frame says (HU4).")]
pub enum TodoEvent {
    #[schemars(description = "The Extension became the Todo's owner.")]
    Owned,
    #[schemars(description = "Its lease lapsed and the Todo went back to whoever made it owner.")]
    Lapsed,
    #[schemars(
        description = "The user or an Agent made someone else the owner (HU4); never on its own `todo.ask`."
    )]
    Taken,
    #[schemars(
        description = "The user answered its question (HU5); the frame's `answer` holds the answer."
    )]
    Answered,
    #[schemars(
        description = "HU27: a CI step is ready to land and its pull request waits to be opened; the frame's `branch` names it."
    )]
    Ready,
    #[schemars(description = "HU68: the last open blocker of a Todo the Extension owns is done.")]
    Unblocked,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU27: a pushed branch whose pull request roundup opens. `title` and `body` are the landing\nstep's own summary of the change and quote no Todo thread."
)]
pub struct ReadyChange {
    pub branch: String,
    pub base: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(description = "What an `agent` frame says (HU4b).")]
pub enum AgentEvent {
    #[schemars(description = "The Agent the Extension started ended.")]
    Ended,
    #[schemars(
        description = "HU86: the Agent the Extension started finished its turn and waits; sent once per turn end."
    )]
    Idle,
    #[schemars(description = "HU140: the Agent is stalled; `cause` says how; sent once per stall.")]
    Stalled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(description = "How an Agent ended, in an `agent` frame (HU4b).")]
pub enum AgentResult {
    Done,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "t", rename_all = "camelCase")]
#[schemars(
    description = "A frame roundup writes to an Extension. An Extension ignores a `t` it does not know."
)]
pub enum ToExtension {
    #[schemars(
        description = "What roundup offers, what this Extension is granted and the component kinds it draws."
    )]
    Hello {
        offers: Vec<Capability>,
        granted: Vec<Capability>,
        components: Vec<String>,
    },
    #[schemars(description = "Run the action `name`.")]
    Run {
        #[specta(type = specta_typescript::Number)]
        id: u64,
        name: String,
        #[specta(type = BTreeMap<String, specta_typescript::Unknown>)]
        args: Value,
    },
    #[schemars(description = "The answer of a `call`: `result`, or `error`.")]
    CallResult {
        #[specta(type = specta_typescript::Number)]
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional, type = specta_typescript::Unknown)]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        error: Option<CallError>,
    },
    #[schemars(description = "The answer of a `show`: `render`, or `refused`.")]
    Shown {
        ask: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        render: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        refused: Option<Refused>,
    },
    #[schemars(description = "The user pressed a button of render `render`.")]
    Click {
        id: String,
        render: String,
        element: String,
        action: String,
        #[specta(type = BTreeMap<String, specta_typescript::Unknown>)]
        args: Value,
        #[specta(type = BTreeMap<String, specta_typescript::Unknown>)]
        inputs: Value,
        by: By,
        via: Via,
    },
    #[schemars(
        description = "EP19: the owner's Ask to the Extension's Mode, sent only from the attested App."
    )]
    Ask {
        id: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        item: Option<String>,
        by: By,
        via: Via,
    },
    #[schemars(
        description = "HU4: a Todo changed hands for an Extension granted `todos.own`. `hold` is the hold's id."
    )]
    Todo {
        id: u32,
        #[specta(type = specta_typescript::Number)]
        hold: u64,
        event: TodoEvent,
        #[schemars(description = "HU5: the user's text or choice, on `answered` only.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        answer: Option<String>,
        #[schemars(description = "HU27: the change to open a pull request for, on `ready` only.")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        ready: Option<ReadyChange>,
    },
    #[schemars(description = "HU4b: an Agent an Extension granted `todos.own` started ended.")]
    Agent {
        event: AgentEvent,
        agent: String,
        result: AgentResult,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[specta(optional)]
        cause: Option<StallCause>,
        #[serde(default, rename = "waitingOn", skip_serializing_if = "Vec::is_empty")]
        #[specta(optional, type = Vec<String>)]
        waiting_on: Vec<String>,
    },
    #[schemars(
        description = "ED4: typed questions of one decision point, for an Extension granted `decide`; it answers with `decided`."
    )]
    Decide {
        id: String,
        point: String,
        state: String,
        questions: Vec<Question>,
    },
    #[schemars(description = "The Extension ends.")]
    Stop { reason: StopReason },
}

#[must_use]
pub fn schemas() -> (Value, Value) {
    fn bare(mut schema: Value) -> Value {
        fn strip(value: &mut Value) {
            match value {
                Value::Object(map) => {
                    if map.get("description").is_some_and(Value::is_string) {
                        map.remove("description");
                    }
                    map.values_mut().for_each(strip);
                }
                Value::Array(items) => items.iter_mut().for_each(strip),
                _ => {}
            }
        }
        strip(&mut schema);
        schema
    }
    (
        bare(schemars::schema_for!(FromExtension).to_value()),
        bare(schemars::schema_for!(ToExtension).to_value()),
    )
}
