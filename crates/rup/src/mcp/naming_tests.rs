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
        // Its `id` is the Agent whose report is accepted.
        ("message.acceptResult", true, false),
        // An `id` that names a Todo or a Message, and a self id the shim fills.
        ("todo.get", false, false),
        ("message.get", false, false),
        ("agent.context", false, false),
        ("terminal.read", false, false),
        ("pad.read", false, false),
    ] {
        assert_eq!(says(method), (agent, owner), "{method}");
    }
}
