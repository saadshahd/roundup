use super::*;
use std::collections::BTreeMap;

/// C5459c: a `Text<N>` field adds `maxLength` to the input schema; nothing else of it may change.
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
    // Captured from main 09f5f6611, plus D11's `kept` and U7287's report `confidence` and `caveats` and PW2's `walk` link kind and T21's For Agents fold and P7499a's Pad `visibility` and ST1's `settings` and HU8's `worktree` and IA8643f's `worktree` fate on `rail.remove` and A8645e's `pin` and SCL8683's `restore` link kind and RWM1b's `fresh` on `agent.worktreeState` and B56a's `within` on `agent.wake` and T9430a's `handling` on the Todo methods and T9432a's `metric` and `kill_on` on `todo.create` and I12's optional `on` and WL10755f's `project` on `project.setWorktrees` and U9569a's field descriptions on `message.report` and AX11208a's `urgent` on `message.send` and AX11771a's `agent.interrupt` description and SA11346b's `pr_closes` on the Todo methods and U4593's naming sentences only on tools that take an Agent or owner: descriptions, names, schemas, reshaping, injection and role sets.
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
                // P9a, T6a: the key `rup` made is random; the row pins that it made one.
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
            (offer.method, row)
        })
        .collect();
    for (method, expected) in before["commands"].as_object().unwrap() {
        assert_eq!(rows.get(method.as_str()), Some(expected), "{method}");
    }
    for (role, list) in [("agents", tools(false)), ("doors", door_tools())] {
        // Pin the base methods' entire role sets without making additions update this record.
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
    // `rail.removeSelection` is the user's alone and is no tool.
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
