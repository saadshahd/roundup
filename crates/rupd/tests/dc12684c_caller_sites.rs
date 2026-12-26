use super::st_start_settings::{Marks, detached_call};
use serde_json::json;

const FORBIDDEN: i64 = rpc::code::FORBIDDEN;

#[tokio::test]
async fn dc12684c_every_call_that_depends_on_the_caller_asks_agent_of_peer() {
    let (spawn, agents) = detached_call(
        Marks::Own,
        "agent.spawn",
        |dir| json!({"cwd": dir, "settings": {"env": {"A": "1"}}}),
    )
    .await;
    assert_eq!(spawn["error"]["code"], FORBIDDEN, "{spawn}");
    assert!(
        spawn["error"]["message"]
            .as_str()
            .unwrap()
            .contains("settings")
    );
    assert_eq!(agents, 1, "only the user's Agent");

    let (find, _) = detached_call(Marks::Own, "search.find", |_| json!({"query": "x"})).await;
    assert_eq!(find["error"]["code"], FORBIDDEN, "{find}");

    let (write, _) = detached_call(
        Marks::Own,
        "terminal.write",
        |_| json!({"id": "999999", "data": ""}),
    )
    .await;
    assert_eq!(
        write["error"]["message"], "not found: terminal 999999",
        "refused as an Agent's call: {write}"
    );

    let (user, _) = detached_call(Marks::Removed, "search.find", |_| json!({"query": "x"})).await;
    assert!(user.get("error").is_none(), "{user}");
}
