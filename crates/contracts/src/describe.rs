use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;

pub(crate) struct Declared {
    pub name: &'static str,
    pub description: &'static str,
    pub params: fn() -> Value,
    pub result: fn() -> Value,
}

pub(crate) fn schema_of<T: JsonSchema>() -> Value {
    schemars::schema_for!(T).to_value()
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MethodSummary {
    pub name: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MethodList {
    pub methods: Vec<MethodSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct DescribeParams {
    pub method: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "A call that validates against the method's `params` schema and the reply that validates against its `result`."
)]
pub struct MethodExample {
    #[specta(type = specta_typescript::Unknown)]
    pub params: Value,
    #[specta(type = specta_typescript::Unknown)]
    pub result: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct MethodDescription {
    pub name: String,
    pub summary: String,
    pub description: String,
    #[schemars(description = "JSON Schema documents.")]
    #[specta(type = specta_typescript::Unknown)]
    pub params: Value,
    #[specta(type = specta_typescript::Unknown)]
    pub result: Value,
    pub example: MethodExample,
}

fn first_sentence(text: &str) -> &str {
    match text.find(". ") {
        Some(end) => &text[..=end],
        None => text,
    }
}

pub fn list() -> MethodList {
    let mut all = crate::declarations::metadata();
    all.sort_by_key(|m| m.name);
    let methods = all
        .iter()
        .map(|m| MethodSummary {
            name: m.name.to_string(),
            summary: first_sentence(m.description).to_string(),
        })
        .collect();
    MethodList { methods }
}

pub const EVENT_NAMES: &[&str] = &[
    "workstream.updated",
    "ask.changed",
    "terminal.title",
    "terminal.status",
    "terminal.exited",
    "terminal.changed",
    "phone.changed",
    "guard.refused",
    "terminal.shown",
    "todo.created",
    "todo.updated",
    "todo.restored",
    "todo.unblocked",
    "todo.deleted",
    "todo.commented",
    "todo.commentsRead",
    "todo.refAdded",
    "todo.refRemoved",
    "todo.prChecked",
    "agent.callItADay",
    "pad.changed",
    "board.changed",
    "pad.renamed",
    "pad.deleted",
    "message.sent",
    "message.delivered",
    "message.dropped",
    "agent.status",
    "agent.channel",
    "agent.stray",
    "agent.toolCall",
    "agent.servers",
    "agent.worktreeState",
    "agent.printedCommands",
    "agent.resourcesChanged",
    "mac.loadChanged",
    "agent.completed",
    "deliverable.published",
    "deliverable.changed",
    "rail.changed",
    "rail.nodesChanged",
    "rail.removalFailed",
    "feedback.drafted",
    "rail.renamed",
    "project.requested",
    "workstream.queueChanged",
    "action.userChanged",
    "extension.problem",
    "extension.answered",
    "panel.changed",
    "config.changed",
    "config.problem",
];

pub fn closest(method: &str) -> Option<&'static str> {
    crate::declarations::metadata()
        .iter()
        .map(|m| (strsim::levenshtein(method, m.name), m.name))
        .min()
        .map(|(_, name)| name)
}

pub fn siblings(method: &str) -> Vec<&'static str> {
    let Some((noun, _)) = method.split_once('.') else {
        return Vec::new();
    };
    let mut names: Vec<&'static str> = crate::declarations::metadata()
        .iter()
        .map(|m| m.name)
        .filter(|name| name.split_once('.').is_some_and(|(n, _)| n == noun))
        .collect();
    names.sort_unstable();
    names
}

pub fn describe_all() -> Vec<MethodDescription> {
    crate::declarations::declared()
        .iter()
        .map(|d| {
            let (params, result) = ((d.params)(), (d.result)());
            let example = MethodExample {
                params: example_of(&params),
                result: example_of(&result),
            };
            MethodDescription {
                name: d.name.to_string(),
                summary: first_sentence(d.description).to_string(),
                description: d.description.to_string(),
                params,
                result,
                example,
            }
        })
        .collect()
}

pub fn example_of(schema: &Value) -> Value {
    sample(schema, schema, 0)
}

fn sample(node: &Value, root: &Value, depth: usize) -> Value {
    let Some(map) = node.as_object() else {
        return Value::Null;
    };
    if depth > 12 {
        return Value::Null;
    }
    if let Some(reference) = map.get("$ref").and_then(Value::as_str) {
        let target = reference
            .strip_prefix('#')
            .and_then(|pointer| root.pointer(pointer));
        let mut value = target.map_or(Value::Null, |t| sample(t, root, depth + 1));
        if map.len() > 1 {
            let mut rest = map.clone();
            rest.remove("$ref");
            if let Value::Object(more) = sample(&Value::Object(rest), root, depth + 1) {
                match &mut value {
                    Value::Object(have) => have.extend(more),
                    have => *have = Value::Object(more),
                }
            }
        }
        return value;
    }
    if let Some(value) = map.get("const") {
        return value.clone();
    }
    if let Some(first) = map
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|v| v.first())
    {
        return first.clone();
    }
    let mut value = sample_typed(map, root, depth);
    for key in ["allOf", "oneOf", "anyOf"] {
        let choices = map.get(key).and_then(Value::as_array);
        let used = if key == "allOf" {
            choices.map(Vec::len)
        } else {
            Some(1)
        };
        for choice in choices.into_iter().flatten().take(used.unwrap_or(0)) {
            match (&mut value, sample(choice, root, depth + 1)) {
                (Value::Object(have), Value::Object(more)) => have.extend(more),
                (have, more) if have.is_null() => *have = more,
                _ => {}
            }
        }
    }
    value
}

fn sample_typed(map: &Map<String, Value>, root: &Value, depth: usize) -> Value {
    let kind = match map.get("type") {
        Some(Value::String(kind)) => kind.as_str(),
        Some(Value::Array(kinds)) => kinds
            .iter()
            .filter_map(Value::as_str)
            .find(|k| *k != "null")
            .unwrap_or("null"),
        _ => "null",
    };
    match kind {
        "object" => {
            let required: Vec<&str> = map
                .get("required")
                .and_then(Value::as_array)
                .map(|r| r.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let properties = map.get("properties").and_then(Value::as_object);
            let mut out = Map::new();
            for name in required {
                let property = properties.and_then(|p| p.get(name));
                out.insert(
                    name.to_string(),
                    property.map_or(Value::Null, |p| sample(p, root, depth + 1)),
                );
            }
            Value::Object(out)
        }
        "array" => {
            let count = map.get("minItems").and_then(Value::as_u64).unwrap_or(0);
            let items = map
                .get("items")
                .map_or(Value::Null, |i| sample(i, root, depth + 1));
            Value::Array((0..count).map(|_| items.clone()).collect())
        }
        "string" => match map.get("format").and_then(Value::as_str) {
            Some("uuid") => json!("00000000-0000-0000-0000-000000000000"),
            Some("date-time") => json!("2026-01-01T00:00:00Z"),
            _ => json!(
                "x".repeat(map.get("minLength").and_then(Value::as_u64).unwrap_or(1) as usize)
            ),
        },
        "integer" | "number" => map.get("minimum").cloned().unwrap_or(json!(0)),
        "boolean" => json!(false),
        _ => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i11546_event_names_list_every_event() {
        let schema = schema_of::<crate::event::EventData>();
        let from_schema: Vec<&str> = schema["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.pointer("/properties/name/const").and_then(Value::as_str))
            .collect();
        assert_eq!(from_schema, EVENT_NAMES);
    }
}
