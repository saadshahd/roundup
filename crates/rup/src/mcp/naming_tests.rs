use super::*;

#[test]
fn u4593_only_tools_that_take_an_agent_or_owner_say_how_to_name_one() {
    let offers = commands(true);
    let says = |method: &str| {
        let offer = offers.iter().find(|offer| offer.method == method).unwrap();
        let text = offer.tool.description.as_deref().unwrap_or_default();
        (
            text.contains("`name:<Rail name>`"),
            text.contains("explicit Actors"),
        )
    };
    for (method, agent, owner) in [
        ("message.send", true, false),
        ("agent.wake", true, false),
        ("agent.stop", true, false),
        ("workstream.rewind", true, false),
        ("todo.create", true, true),
        ("todo.list", true, true),
        ("project.todoAssign", true, true),
        ("message.acceptResult", true, false),
        ("todo.get", false, false),
        ("message.get", false, false),
        ("agent.context", false, false),
        ("terminal.read", false, false),
        ("pad.read", false, false),
    ] {
        assert_eq!(says(method), (agent, owner), "{method}");
    }
}

#[test]
fn bd1_the_shim_offers_the_board_tools_and_no_presence() {
    let names: Vec<String> = tools(false)
        .into_iter()
        .map(|offered| offered.tool.name.to_string())
        .collect();
    assert!(names.iter().any(|name| name == "board_read"), "{names:?}");
    assert!(names.iter().any(|name| name == "board_edit"), "{names:?}");
    assert!(!names.iter().any(|name| name.contains("presence")));
}

#[test]
fn o9_the_brief_and_the_tool_description_name_order_and_prompt() {
    let description = agent_spawn()
        .tool
        .description
        .unwrap_or_default()
        .to_string();
    assert!(
        description.contains("`order`") && description.contains("`prompt`"),
        "{description}"
    );
}

#[test]
fn sok1_the_spawn_tool_describes_order_kind() {
    let description = agent_spawn()
        .tool
        .description
        .unwrap_or_default()
        .to_string();
    assert!(description.contains("`kind`"), "{description}");
}

#[test]
fn o22_the_spawn_description_says_a_long_ask_is_shown_cut() {
    let description = agent_spawn()
        .tool
        .description
        .unwrap_or_default()
        .to_string();
    assert!(
        description.contains("over 200 characters it is shown cut"),
        "{description}"
    );
}
