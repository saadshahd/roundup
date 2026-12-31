use super::*;
use std::collections::BTreeMap;

fn without_max_length(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("maxLength");
            map.values_mut().for_each(without_max_length);
        }
        Value::Array(items) => items.iter_mut().for_each(without_max_length),
        _ => {}
    }
}

#[test]
fn c4_declarations_preserve_mcp_policy() {
    let before: Value = serde_json::from_str(include_str!("fixtures/c4-before.json")).unwrap();
    let rows: BTreeMap<_, _> = commands(true)
        .into_iter()
        .map(|offer| {
            let mut params = offer.params(
                "fixture-agent",
                Some(JsonObject::from_iter([
                    ("id".into(), "supplied-id".into()),
                    ("reader".into(), "supplied-reader".into()),
                ])),
            );
            if params.get("operation").is_some() {
                params["operation"] = "made".into();
            }
            let mut row = serde_json::json!({
                    "tool": offer.tool, "params": params,
                    "takes_params": offer.input != Input::None && offer.input != Input::OwnId,
                    "own_id": matches!(offer.input, Input::OwnId | Input::ArgumentsWithOwnId),
                    "own_reader": offer.input == Input::ArgumentsWithOwnReader,
                    "waits_for_user": offer.delivery == Delivery::WaitsForUser,
                    "door_only": offer.audience == Audience::DoorOnly,
                    "stream": offer.delivery == Delivery::Stream,
            });
            without_max_length(&mut row["tool"]["inputSchema"]);
            if super::TERMINAL_ID_METHODS.contains(&offer.method)
                && let Some(Value::Object(id)) =
                    row["tool"]["inputSchema"]["properties"].get_mut("id")
            {
                id.remove("description");
            }
            if offer.method == "message.send" {
                row["tool"]["inputSchema"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("urgent");
            }
            if offer.method == "events.subscribe" {
                row["tool"]["inputSchema"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("names");
            }
            if matches!(offer.method, "todo.create" | "todo.update") {
                row["tool"]["inputSchema"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("pr_closes");
            }
            if offer.method == "agent.spawn" {
                row["tool"]["inputSchema"]["properties"]
                    .as_object_mut()
                    .unwrap()
                    .remove("group");
                row["tool"]["inputSchema"]["$defs"]
                    .as_object_mut()
                    .unwrap()
                    .remove("SpawnGroup");
            }
            (offer.method, row)
        })
        .collect();
    for (method, expected) in before["commands"].as_object().unwrap() {
        assert_eq!(rows.get(method.as_str()), Some(expected), "{method}");
    }
    for (role, list) in [("agents", tools(false)), ("doors", door_tools())] {
        let mut methods: Vec<_> = list
            .iter()
            .map(|offer| offer.method)
            .filter(|method| before["commands"].get(*method).is_some())
            .collect();
        methods.sort_unstable();
        assert_eq!(serde_json::to_value(methods).unwrap(), before[role]);
    }
}

#[test]
fn a5168a_only_a_door_is_offered_the_tools() {
    let names = |door| -> Vec<String> {
        tools(door)
            .into_iter()
            .map(|offer| offer.tool.name.to_string())
            .filter(|name| name.starts_with("github_"))
            .collect()
    };
    assert!(names(false).is_empty());
    assert_eq!(names(true).len(), 5);
}

#[test]
fn af8717a_the_mcp_remove_tools_take_no_worktree_field() {
    let offer = commands(true)
        .into_iter()
        .find(|offer| offer.method == "rail.remove")
        .unwrap();
    let schema = Value::Object((*offer.tool.input_schema).clone());
    assert!(schema["properties"]["worktree"].is_null());
    assert!(schema["$defs"]["WorktreeFate"].is_null());
}

#[test]
fn ta11488_the_terminal_tools_describe_id_as_a_terminal_id() {
    ta11504_a_missing_terminal_tool_fails_the_id_description_check();
}

#[test]
fn ta11504_a_missing_terminal_tool_fails_the_id_description_check() {
    let offers = commands(true);
    for method in super::TERMINAL_ID_METHODS {
        if method == "terminal.snapshot" {
            continue;
        }
        let offer = offers
            .iter()
            .find(|offer| offer.method == method)
            .unwrap_or_else(|| panic!("{method} is not offered"));
        let described = offer.tool.input_schema["properties"]["id"]["description"]
            .as_str()
            .unwrap_or_else(|| panic!("{method} has no id description"));
        assert!(
            described.contains("`terminal_id`") && described.contains("`rail.tree`"),
            "{method}"
        );
    }
}

#[test]
fn b11734_message_send_describes_body_as_the_words() {
    let offer = commands(true)
        .into_iter()
        .find(|offer| offer.method == "message.send")
        .expect("message.send is not offered");
    let described = offer.tool.input_schema["properties"]["body"]["description"]
        .as_str()
        .expect("body has no description");
    assert!(
        described.contains("words")
            && described.contains("`text`")
            && described.contains("`message`"),
        "{described}"
    );
}

#[test]
fn b13318_message_send_describes_to_as_the_recipient() {
    let offer = commands(true)
        .into_iter()
        .find(|offer| offer.method == "message.send")
        .expect("message.send is not offered");
    let described = offer.tool.input_schema["properties"]["to"]["description"]
        .as_str()
        .expect("to has no description");
    assert!(described.contains("Recipient"), "{described}");
}
